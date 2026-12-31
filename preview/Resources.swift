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
}

struct Geometry: Decodable { let bounds: [Double] }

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
