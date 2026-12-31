import Foundation
import WebKit
import Darwin
import UniformTypeIdentifiers

struct Launch: Decodable {
    let root: String
    let target: String
    let cache: String
    let scratch: String
    let screenshot: String?
    let docked: Bool?
    let bounds: [Double]?
    let language: Int?
}

// The live control pipe cannot change the launch origin, cache or output path.
struct PreviewUpdate: Decodable {
    let bounds: [Double]?
    let language: Int?
}

enum PreviewError: LocalizedError {
    case denied, unavailable, large, unsupported, invalid
    var errorDescription: String? {
        switch self {
        case .denied: return "已拦截不在项目内的文件或外部地址"
        case .unavailable: return "文件不存在或无法读取"
        case .large: return "文件超过预览大小限制"
        case .unsupported: return "暂不支持此文件格式"
        case .invalid: return "无法解析预览内容"
        }
    }
}

// A preview is either one loopback origin, or a synthetic read-only origin.
// No file:// origin, global URL interceptor or externally accessible server.
struct Origin {
    let first: URL
    let isLocalFile: Bool

    init(_ target: String) throws {
        if target.contains("://") {
            guard let url = URL(string: target), ["http", "https"].contains(url.scheme?.lowercased()),
                  ["localhost", "127.0.0.1", "[::1]", "::1"].contains(url.host?.lowercased()),
                  url.user == nil, url.password == nil,
                  (1...65535).contains(url.port ?? 80) else { throw PreviewError.denied }
            first = url
            isLocalFile = false
        } else {
            var parts = URLComponents()
            parts.scheme = "stars-local"
            parts.host = "project"
            parts.path = "/" + target
            guard let url = parts.url else { throw PreviewError.invalid }
            first = url
            isLocalFile = true
        }
    }

    func allows(_ url: URL?) -> Bool {
        guard let url, url.user == nil, url.password == nil,
              url.scheme?.lowercased() == first.scheme?.lowercased(),
              url.host?.lowercased() == first.host?.lowercased() else { return false }
        let fallback = first.scheme?.lowercased() == "https" ? 443 : 80
        return (url.port ?? fallback) == (first.port ?? fallback)
    }

    var networkPolicy: String {
        // Only resources from the very same preview origin may be loaded.
        var rules: [[String: Any]] = ["http", "https", "ws", "wss", "ftp", "file"].map { scheme in
            ["trigger": ["url-filter": "^" + scheme + "://"], "action": ["type": "block"]]
        }
        if !isLocalFile, let host = first.host {
            let hostname = host.lowercased().replacingOccurrences(of: ".", with: "\\.")
                .replacingOccurrences(of: "[", with: "\\[").replacingOccurrences(of: "]", with: "\\]")
            let secure = first.scheme?.lowercased() == "https"
            let defaultPort = secure ? 443 : 80
            let port = first.port ?? defaultPort
            let suffixes = port == defaultPort ? ["", ":\(port)"] : [":\(port)"]
            for scheme in secure ? ["https", "wss"] : ["http", "ws"] {
                for suffix in suffixes {
                    rules.append(["trigger": ["url-filter": "^\(scheme)://\(hostname)\(suffix)/"],
                                  "action": ["type": "ignore-previous-rules"]])
                }
            }
        }
        let data = try! JSONSerialization.data(withJSONObject: rules)
        return String(decoding: data, as: UTF8.self)
    }
}

let mediaTypes: Set<String> = ["mp4","m4v","mov","mp3","m4a","aac","wav","flac","webm","ogg","aiff"]
let imageTypes: Set<String> = ["jpg","jpeg","png","gif","webp","svg","heic","avif","bmp","tiff"]
let webTypes: [String:String] = [
    "htm":"text/html","html":"text/html","css":"text/css","js":"text/javascript","mjs":"text/javascript",
    "woff":"font/woff","woff2":"font/woff2","ttf":"font/ttf","otf":"font/otf","ico":"image/x-icon"
]

final class ProjectFiles {
    private let directory: Int32

    init(root: String) throws {
        directory = Darwin.open(root, O_RDONLY | O_NOFOLLOW | O_DIRECTORY | O_CLOEXEC)
        guard directory >= 0 else { throw PreviewError.denied }
    }
    deinit { Darwin.close(directory) }

    // Walk an already opened directory with openat, refusing symlinks at
    // every step. A concurrent rename cannot turn a checked file into a link.
    func read(_ relative: String, limit: Int64) throws -> FileHandle {
        let components = relative.components(separatedBy: "/")
        guard !components.isEmpty, components.count <= 64,
              components.allSatisfy({ !$0.isEmpty && !$0.hasPrefix(".") && !$0.contains("\\")
                  && !$0.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains) })
        else { throw PreviewError.denied }
        var fd = dup(directory)
        guard fd >= 0 else { throw PreviewError.unavailable }
        defer { if fd >= 0 { Darwin.close(fd) } }
        for (i, name) in components.enumerated() {
            let flags = O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK | (i == components.count-1 ? 0 : O_DIRECTORY)
            let next = openat(fd, name, flags)
            guard next >= 0 else { throw PreviewError.unavailable }
            Darwin.close(fd); fd = next
        }
        var info = stat()
        guard fstat(fd, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG, info.st_nlink == 1 else { throw PreviewError.denied }
        guard info.st_size <= limit else { throw PreviewError.large }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        fd = -1
        return handle
    }

    func data(_ relative: String, limit: Int) throws -> Data {
        let handle = try read(relative, limit: Int64(limit))
        defer { try? handle.close() }
        let bytes = try handle.read(upToCount: limit + 1) ?? Data()
        guard bytes.count <= limit else { throw PreviewError.large }
        return bytes
    }

    func media(_ relative: String, cache: String) throws -> URL {
        let ext = (relative as NSString).pathExtension.lowercased()
        guard mediaTypes.contains(ext) else { throw PreviewError.unsupported }
        // AVKit needs a seekable URL. Give it an isolated copy of the verified
        // descriptor, never the original path (which could be replaced).
        let input = try read(relative, limit: 512 << 20)
        defer { try? input.close() }
        let url = URL(fileURLWithPath: cache).appendingPathComponent(UUID().uuidString + "." + ext)
        let fd = Darwin.open(url.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { throw PreviewError.unavailable }
        let out = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? out.close() }
        var remaining = 512 << 20
        do {
            while let chunk = try input.read(upToCount: 1 << 20), !chunk.isEmpty {
                remaining -= chunk.count
                guard remaining >= 0 else { throw PreviewError.large }
                try out.write(contentsOf: chunk)
            }
        } catch {
            try? FileManager.default.removeItem(at: url)
            throw error
        }
        return url
    }
}

func escape(_ value: String) -> String {
    value.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
        .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
}

func markdown(_ source: String) -> String {
    // Deliberately no raw HTML in Markdown. Relative images and links go
    // through the same scheme handler and bounds checks as the main file.
    func inline(_ line: String) -> String {
        var output = escape(line)
        for (pattern, html) in [
            (#"\x60([^\x60]+)\x60"#, "<code>$1</code>"),
            (#"\*\*([^*]+)\*\*"#, "<b>$1</b>"),
            (#"!\[([^\]]*)\]\(([^()\s]+)\)"#, #"<img alt="$1" src="$2">"#),
            (#"\[([^\]]+)\]\(([^()\s]+)\)"#, #"<a href="$2">$1</a>"#)
        ] {
            output = output.replacingOccurrences(of: pattern, with: html, options: .regularExpression)
        }
        return output
    }
    var html = """
    <!DOCTYPE html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src stars-local: data:">
    <style>
    :root{color-scheme:dark}body{max-width:820px;margin:30px auto;padding:0 7%;background:#0d1018;color:#dce4f5;
    font:13px/18px Inter,-apple-system,BlinkMacSystemFont,"PingFang SC",sans-serif;overflow-wrap:anywhere}
    h1,h2,h3{font-weight:600;color:#eef2ff}h1{font-size:20px;line-height:26px}
    h2{font-size:15px;line-height:20px}h3{font-size:13px;line-height:18px}
    h1,h2{border-bottom:1px solid #283146;padding-bottom:.35em}
    code,pre{font:12.5px/19px "JetBrains Mono","Maple Mono NF CN","SF Mono",Menlo,monospace;background:#181e2e;border-radius:5px}
    pre{padding:14px;overflow:auto}code{padding:2px 5px;color:#f5c67b}a{color:#38bdf8}img{max-width:100%}
    blockquote{border-left:3px solid #38bdf8;color:#a1aec5;margin:0;padding-left:14px}
    li{margin-left:1.2em}hr{border:0;border-top:1px solid #2d3650}
    </style>
    """
    var code = false
    for line in source.components(separatedBy: "\n") {
        if line.hasPrefix("\u{60}\u{60}\u{60}") || line.hasPrefix("~~~") {
            html += code ? "</pre>" : "<pre>"
            code.toggle()
            continue
        }
        if code { html += escape(line) + "\n"; continue }
        let depth = line.prefix(while: { $0 == "#" }).count
        if (1...6).contains(depth), line.dropFirst(depth).first == " " {
            html += "<h\(depth)>\(inline(String(line.dropFirst(depth+1))))</h\(depth)>"
        } else if line.hasPrefix("- ") || line.hasPrefix("* ") {
            html += "<li>\(inline(String(line.dropFirst(2))))</li>"
        } else if line.hasPrefix("> ") {
            html += "<blockquote>\(inline(String(line.dropFirst(2))))</blockquote>"
        } else if line == "---" {
            html += "<hr>"
        } else {
            html += line.isEmpty ? "<br>" : "<div>\(inline(line))</div>"
        }
    }
    return html
}

final class LocalScheme: NSObject, WKURLSchemeHandler {
    let files: ProjectFiles
    let origin: Origin
    private let work = DispatchQueue(label: "dev.stars.preview.files", qos: .userInitiated)
    private var active = Set<ObjectIdentifier>()
    init(files: ProjectFiles, origin: Origin) {
        self.files = files
        self.origin = origin
    }

    private func load(_ url: URL) throws -> (Data, String) {
        guard origin.isLocalFile, origin.allows(url), let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              components.path.hasPrefix("/") else { throw PreviewError.denied }
        let filename = String(components.path.dropFirst())
        let ext = (filename as NSString).pathExtension.lowercased()
        if ext == "md" || ext == "markdown" {
            let data = try files.data(filename, limit: 2 << 20)
            guard let text = String(data: data, encoding: .utf8) else { throw PreviewError.invalid }
            return (Data(markdown(text).utf8), "text/html")
        }
        if let mime = webTypes[ext] {
            return (try files.data(filename, limit: 16 << 20), mime)
        }
        if imageTypes.contains(ext), let mime = UTType(filenameExtension: ext)?.preferredMIMEType {
            return (try files.data(filename, limit: 48 << 20), mime)
        }
        throw PreviewError.unsupported
    }

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        let id = ObjectIdentifier(task as AnyObject)
        guard let url = task.request.url else { task.didFailWithError(PreviewError.invalid); return }
        active.insert(id)
        work.async {
            let result = Result { try self.load(url) }
            DispatchQueue.main.async {
                guard self.active.remove(id) != nil else { return }
                do {
                    let (bytes, mime) = try result.get()
                    task.didReceive(URLResponse(url: url, mimeType: mime, expectedContentLength: bytes.count,
                                                textEncodingName: mime.hasPrefix("text/") ? "UTF-8" : nil))
                    task.didReceive(bytes)
                    task.didFinish()
                } catch { task.didFailWithError(error) }
            }
        }
    }

    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {
        active.remove(ObjectIdentifier(task as AnyObject))
    }
}

// One locale per helper. The private pipe carries only an index, never
// executable strings or translations from a page or third-party extension.
struct PreviewLanguage {
    let index: Int
    init(_ value: Int?) {
        index = value.flatMap { (0...5).contains($0) ? $0 : nil } ?? 0
    }

    func callAsFunction(_ key: String) -> String {
        guard index != 0, let row = Self.table[key], index <= row.count else { return key }
        return row[index - 1]
    }

    // Same order as Rust's locale::LANGUAGES. Simplified Chinese is the key,
    // then French, English, Japanese, Korean and German.
    static let table: [String: [String]] = [
        "预览": ["Aperçu", "Preview", "プレビュー", "미리 보기", "Vorschau"],
        "关闭预览": ["Fermer l’aperçu", "Close Preview", "プレビューを閉じる", "미리 보기 닫기", "Vorschau schließen"],
        "刷新": ["Actualiser", "Reload", "再読み込み", "새로고침", "Neu laden"],
        "后退": ["Précédent", "Back", "戻る", "뒤로", "Zurück"],
        "前进": ["Suivant", "Forward", "進む", "앞으로", "Vorwärts"],
        "编辑": ["Édition", "Edit", "編集", "편집", "Bearbeiten"],
        "剪切": ["Couper", "Cut", "カット", "오려두기", "Ausschneiden"],
        "拷贝": ["Copier", "Copy", "コピー", "복사하기", "Kopieren"],
        "粘贴": ["Coller", "Paste", "ペースト", "붙여넣기", "Einsetzen"],
        "全选": ["Tout sélectionner", "Select All", "すべてを選択", "모두 선택", "Alles auswählen"],
        "撤销": ["Annuler", "Undo", "取り消す", "실행 취소", "Widerrufen"],
        "选择页面元素，截取布局与样式": [
            "Sélectionner un élément de la page pour capturer sa disposition et ses styles", "Select an element to capture its layout and styles",
            "ページ上の要素を選んでレイアウトとスタイルを取得", "페이지 요소를 선택해 레이아웃과 스타일 캡처",
            "Element auswählen, um Layout und Stile zu erfassen"
        ],
        "选取元素": ["Inspecter", "Inspect", "要素を選択", "요소 선택", "Auswählen"],
        "结束选取": ["Terminer", "Done", "選択を終了", "선택 종료", "Fertig"],
        "跟随 Stars 窗口": ["Suivre la fenêtre de Stars", "Follow Stars window", "Stars ウインドウに追従", "Stars 윈도우 따라가기", "Stars-Fenster folgen"],
        "跟随 Stars 主窗口": ["L’aperçu suit la fenêtre principale de Stars.", "Following the Stars window", "Stars のメインウインドウに追従中", "Stars 기본 윈도우를 따라가는 중", "Folgt dem Stars-Hauptfenster"],
        "已分离，可自由移动预览窗口": [
            "Aperçu détaché. Vous pouvez déplacer la fenêtre librement.", "Detached. Move the preview window freely.",
            "切り離しました。プレビューを自由に移動できます。", "분리되었습니다. 미리 보기 창을 자유롭게 이동할 수 있습니다.",
            "Vorschau abgelöst und frei verschiebbar."
        ],
        "本机预览": ["Aperçu local", "Local preview", "ローカルプレビュー", "로컬 미리 보기", "Lokale Vorschau"],
        "正在加载…": ["Chargement…", "Loading…", "読み込み中…", "불러오는 중…", "Wird geladen…"],
        "1 页": ["1 page", "1 page", "1 ページ", "1페이지", "1 Seite"],
        "{0} 页": ["{0} pages", "{0} pages", "{0} ページ", "{0}페이지", "{0} Seiten"],
        "本地图片": ["Image locale", "Local image", "ローカル画像", "로컬 이미지", "Lokales Bild"],
        "本地媒体   ·   使用播放控件开始预览": [
            "Média local   ·   Lancez la lecture pour voir l’aperçu", "Local media   ·   Press play to preview",
            "ローカルメディア   ·   再生してプレビュー", "로컬 미디어   ·   재생 버튼을 눌러 미리 보기",
            "Lokale Medien   ·   Zum Ansehen Wiedergabe starten"
        ],
        "无法播放该媒体，请检查文件或编码格式": [
            "Lecture impossible. Vérifiez le fichier et le codec.", "Playback failed. Check the file and codec.",
            "再生できません。ファイルとコーデックを確認してください。", "재생할 수 없습니다. 파일과 코덱을 확인하세요.",
            "Wiedergabe fehlgeschlagen. Datei und Codec prüfen."
        ],
        "预览失败": ["Échec de l’aperçu", "Preview failed", "プレビュー失敗", "미리 보기 실패", "Vorschau fehlgeschlagen"],
        "请确认文件可读取或本机服务正在运行": [
            "Vérifiez l’accès au fichier ou le fonctionnement du serveur local.", "Check file access or the local server.",
            "ファイルの権限またはローカルサーバーを確認してください。", "파일 접근 권한이나 로컬 서버를 확인하세요.",
            "Dateizugriff oder lokalen Server prüfen."
        ],
        "已拦截不在项目内的文件或外部地址": [
            "Accès bloqué à un fichier hors du projet ou à une URL externe.", "Blocked a file outside the project or an external URL.",
            "プロジェクト外のファイルまたは外部 URL をブロックしました。", "프로젝트 외부의 파일 또는 외부 URL을 차단했습니다.",
            "Datei außerhalb des Projekts oder externe URL blockiert."
        ],
        "文件不存在或无法读取": ["Fichier introuvable ou illisible.", "File missing or unreadable.", "ファイルが見つからないか読み取れません。", "파일이 없거나 읽을 수 없습니다.", "Datei fehlt oder ist nicht lesbar."],
        "文件超过预览大小限制": ["Fichier trop volumineux pour l’aperçu.", "File too large to preview.", "ファイルが大きすぎます。", "파일이 너무 커서 미리 볼 수 없습니다.", "Datei zu groß für die Vorschau."],
        "暂不支持此文件格式": ["Format de fichier non pris en charge.", "Unsupported file format.", "非対応のファイル形式です。", "지원하지 않는 파일 형식입니다.", "Dateiformat nicht unterstützt."],
        "无法解析预览内容": ["Impossible d’analyser le contenu de l’aperçu.", "Cannot parse preview content.", "プレビュー内容を解析できません。", "미리 보기 내용을 분석할 수 없습니다.", "Vorschauinhalt nicht lesbar."],
        "悬停查看边界，点击元素检查 HTML、计算样式与截图": [
            "Survolez un élément pour voir ses limites. Cliquez pour examiner le HTML, les styles calculés et la capture.", "Hover to see bounds. Click to inspect HTML, styles and a snapshot.",
            "ポインタで範囲を確認し、クリックして HTML、スタイル、画像を表示", "가리켜서 영역을 확인하고 클릭해 HTML, 스타일, 스크린샷 보기",
            "Auf ein Element zeigen und für HTML, Stile und Bild klicken."
        ],
        "本机预览   ·   选取元素后可加入 Stars 草稿": [
            "Aperçu local   ·   Sélectionnez un élément à ajouter au brouillon dans Stars", "Local preview   ·   Select an element to add it to a Stars draft",
            "ローカルプレビュー   ·   選択した要素を Stars の下書きに追加できます", "로컬 미리 보기   ·   선택한 요소를 Stars 초안에 추가할 수 있습니다",
            "Lokale Vorschau   ·   Element für einen Stars-Entwurf wählen"
        ],
        "页面进程已退出，请刷新": ["Le processus de la page s’est arrêté. Actualisez la page.", "Page process stopped. Reload the page.", "ページが終了しました。再読み込みしてください。", "페이지 프로세스가 종료되었습니다. 새로고침하세요.", "Seitenprozess beendet. Bitte neu laden."],
        "已阻止跨来源导航、嵌入框架或下载": [
            "Navigation vers une autre origine, cadre intégré ou téléchargement bloqué.", "Blocked cross-origin navigation, an embedded frame or a download.",
            "別オリジンへの移動、埋め込みフレームまたはダウンロードをブロックしました。", "다른 출처로의 이동, 삽입 프레임 또는 다운로드를 차단했습니다.",
            "Fremdzugriff, eingebetteten Frame oder Download blockiert."
        ],
        "PDF 中的外部链接已阻止": ["Lien externe du PDF bloqué.", "External PDF link blocked.", "PDF の外部リンクをブロックしました。", "PDF의 외부 링크를 차단했습니다.", "Externer PDF-Link blockiert."],
        "请选择可见的普通页面元素。表单和私密内容不参与选取。": [
            "Sélectionnez un élément visible. Les formulaires et les contenus privés sont exclus.", "Select a visible element. Forms and private content are excluded.",
            "表示中の要素を選択してください。フォームと非公開の内容は対象外です。", "보이는 요소를 선택하세요. 양식과 비공개 내용은 제외됩니다.",
            "Sichtbares Element wählen. Formulare und private Inhalte sind ausgeschlossen."
        ],
        "无法截取该元素，请重新选择": [
            "Capture impossible. Sélectionnez à nouveau l’élément.", "Could not capture the element. Select it again.",
            "要素を取得できません。選び直してください。", "요소를 캡처할 수 없습니다. 다시 선택하세요.",
            "Element konnte nicht erfasst werden. Bitte erneut wählen."
        ],
        "将元素加入 Stars 草稿？": ["Ajouter l’élément au brouillon dans Stars ?", "Add element to a Stars draft?", "要素を Stars の下書きに追加しますか？", "이 요소를 Stars 초안에 추가할까요?", "Element zum Stars-Entwurf hinzufügen?"],
        "请检查截图与文字，移除敏感信息。仅写入草稿，不会自动提交给 Agent。": [
            "Vérifiez la capture et le texte. Retirez toute information sensible. Seul le brouillon sera modifié. Rien ne sera envoyé automatiquement à l’agent.",
            "Review the screenshot and text. Remove sensitive information. This only updates the draft. Nothing is sent to the agent automatically.",
            "画像とテキストを確認し、機密情報を削除してください。下書きにのみ追加され、エージェントには自動送信されません。",
            "스크린샷과 텍스트를 확인하고 민감한 정보를 삭제하세요. 초안에만 추가되며 에이전트에게 자동으로 전송되지 않습니다.",
            "Prüfe Bild und Text und entferne vertrauliche Angaben. Nur der Entwurf wird aktualisiert. Der Agent erhält keine automatische Nachricht."
        ],
        "加入草稿": ["Ajouter au brouillon", "Add to Draft", "下書きに追加", "초안에 추가", "Zum Entwurf hinzufügen"],
        "取消": ["Annuler", "Cancel", "キャンセル", "취소", "Abbrechen"],
        "已取消选取": ["Sélection annulée.", "Selection cancelled.", "選択をキャンセルしました。", "선택을 취소했습니다.", "Auswahl abgebrochen."],
        "请缩小选区或精简草稿后重试": [
            "Réduisez la sélection ou raccourcissez le brouillon, puis réessayez.", "Select a smaller area or shorten the draft and try again.",
            "選択範囲を狭めるか下書きを短くして再試行してください。", "선택 영역을 줄이거나 초안을 줄인 뒤 다시 시도하세요.",
            "Auswahl verkleinern oder Entwurf kürzen und erneut versuchen."
        ],
        "已加入草稿，请在 Stars 中确认后发送": [
            "Ajouté au brouillon. Vérifiez-le dans Stars avant l’envoi.", "Added to draft. Review and send it in Stars.",
            "下書きに追加しました。Stars で確認して送信してください。", "초안에 추가했습니다. Stars에서 확인 후 전송하세요.",
            "Zum Entwurf hinzugefügt. In Stars prüfen und senden."
        ],
        "无法保存选区或连接 Stars": [
            "Impossible d’enregistrer la sélection ou de se connecter à Stars.", "Could not save the selection or connect to Stars.",
            "選択範囲を保存できないか、Stars に接続できません。", "선택 영역을 저장하거나 Stars에 연결할 수 없습니다.",
            "Auswahl nicht gespeichert oder Verbindung zu Stars fehlgeschlagen."
        ]
    ]
}

enum PreviewStatus {
    case text(String), pages(Int), failure(String)

    func render(_ strings: PreviewLanguage) -> String {
        switch self {
        case .text(let key): return strings(key)
        case .failure(let reason): return strings("预览失败") + "  ·  " + strings(reason)
        case .pages(let count):
            let label = strings(count == 1 ? "1 页" : "{0} 页")
            return "PDF   ·   " + label.replacingOccurrences(of: "{0}", with: String(count))
        }
    }
}
