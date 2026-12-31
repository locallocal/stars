import AppKit
import WebKit
import AVKit
import PDFKit

private let surface = NSColor(srgbRed: 0.07, green: 0.086, blue: 0.133, alpha: 1)
private let blue = NSColor(srgbRed: 0.22, green: 0.74, blue: 0.97, alpha: 1)
private let muted = NSColor(srgbRed: 0.63, green: 0.7, blue: 0.8, alpha: 1)

@main
struct PreviewMain {
    static func main() {
        if CommandLine.arguments.contains("--self-test") {
            do { try selfTest(); print("Preview checks passed"); return }
            catch { fputs("\(error)\n", stderr); exit(1) }
        }
        guard let line = readLine(), let launch = try? JSONDecoder().decode(Launch.self, from: Data(line.utf8)),
              let origin = try? Origin(launch.target), let files = try? ProjectFiles(root: launch.root) else { return }
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.appearance = NSAppearance(named: .darkAqua)
        let delegate = PreviewWindow(config: launch, origin: origin, files: files)
        app.delegate = delegate
        withExtendedLifetime(delegate) { app.run() }
    }
}

final class PreviewWindow: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKUIDelegate, PDFViewDelegate {
    let config: Launch
    let origin: Origin
    let files: ProjectFiles
    let window = NSWindow(contentRect: NSRect(x:0, y:0, width:700, height:660),
                          styleMask: [.titled,.closable,.resizable,.miniaturizable,.fullSizeContentView],
                          backing: .buffered, defer: false)
    private let address = NSTextField(labelWithString: "")
    private let status = NSTextField(labelWithString: "")
    private let viewport = NSView()
    private let picker = Picker()
    private var web: WKWebView?
    private var player: AVPlayer?
    private var playbackStatus: NSKeyValueObservation?
    private var media: URL?
    private var back = NSButton()
    private var forward = NSButton()
    private var refresh = NSButton()
    private var design = NSButton()
    private var follow = NSButton()
    private var lastBounds: [Double]?
    private var strings: PreviewLanguage
    private var tips: [(NSButton, String, String)] = []
    private var confirmation: NSAlert?
    private var message = PreviewStatus.text("正在加载…") {
        didSet { renderStatus() }
    }
    private var linked = true
    private var docked: Bool { config.docked == true }
    private var activationObserver: NSObjectProtocol?

    init(config: Launch, origin: Origin, files: ProjectFiles) {
        strings = PreviewLanguage(config.language)
        self.config = config; self.origin = origin; self.files = files
        super.init()
    }

    private func renderStatus() {
        status.stringValue = message.render(strings)
        status.toolTip = status.stringValue
    }

    private func renderLanguage() {
        // Only relabel native controls. setDesign would clear the picker,
        // and recreating the confirmation sheet would discard pending edits.
        menus()
        window.title = "Stars · " + strings("预览")
        address.placeholderString = strings("本机预览")
        for (button, key, shortcut) in tips {
            let title = strings(key)
            button.toolTip = title + shortcut
            button.setAccessibilityLabel(title)
        }
        design.title = " " + strings(picker.isHidden ? "选取元素" : "结束选取")
        renderStatus()
        if let confirmation { localizeConfirmation(confirmation, strings) }
    }

    private func button(_ icon: String, _ tooltip: String, _ action: Selector,
                        shortcut: String = "", title: String = "") -> NSButton {
        let image = NSImage(systemSymbolName: icon, accessibilityDescription: strings(tooltip)) ?? NSImage()
        let item = NSButton(title: title, image: image, target: self, action: action)
        tips.append((item, tooltip, shortcut))
        item.bezelStyle = .accessoryBarAction
        item.isBordered = !title.isEmpty
        item.controlSize = .regular
        item.font = .systemFont(ofSize: 13, weight: .medium)
        item.contentTintColor = muted
        item.imagePosition = title.isEmpty ? .imageOnly : .imageLeading
        item.setContentHuggingPriority(.required, for:.horizontal)
        item.setContentCompressionResistancePriority(.required, for:.horizontal)
        if title.isEmpty { item.widthAnchor.constraint(equalToConstant: 23).isActive = true }
        return item
    }

    private func menus() {
        let menu = NSMenu()
        for (name, entries) in [
            ("预览", [("关闭预览",#selector(NSWindow.performClose(_:)),"w"),("刷新",#selector(reload), "r"),
                      ("后退",#selector(goBack),"["),("前进",#selector(goForward),"]")]),
            ("编辑", [("剪切",#selector(NSText.cut(_:)),"x"),("拷贝",#selector(NSText.copy(_:)),"c"),
                      ("粘贴",#selector(NSText.paste(_:)),"v"),("全选",#selector(NSText.selectAll(_:)),"a"),
                      ("撤销",Selector(("undo:")),"z")])
        ] {
            let item = NSMenuItem(title: strings(name), action: nil, keyEquivalent: "")
            let submenu = NSMenu(title: strings(name))
            for (title, action, key) in entries {
                let entry = submenu.addItem(withTitle: strings(title), action: action, keyEquivalent: key)
                if ["r","[","]"].contains(key) { entry.target = self }
            }
            item.submenu = submenu
            menu.addItem(item)
        }
        NSApp.mainMenu = menu
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        window.minSize = docked ? NSSize(width:300, height:110) : NSSize(width:405, height:320)
        if docked {
            window.styleMask.remove(.resizable)
            window.isMovable = false
            window.hasShadow = false
            for button in [NSWindow.ButtonType.closeButton,.miniaturizeButton,.zoomButton] {
                window.standardWindowButton(button)?.isHidden = true
            }
            activationObserver = NSWorkspace.shared.notificationCenter.addObserver(
                forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
            ) { [weak self] _ in self?.syncVisibility() }
        }
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.titlebarSeparatorStyle = .none
        window.backgroundColor = surface
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.acceptsMouseMovedEvents = true
        window.collectionBehavior = [.fullScreenAuxiliary, .moveToActiveSpace]
        window.center()
        if let rect = config.bounds { position(rect) }
        guard let content = window.contentView else { return }
        back = button("chevron.left", "后退", #selector(goBack), shortcut: "  ⌘[")
        forward = button("chevron.right", "前进", #selector(goForward), shortcut: "  ⌘]")
        refresh = button("arrow.clockwise", "刷新", #selector(reload), shortcut: "  ⌘R")
        design = button("scope", "选择页面元素，截取布局与样式", #selector(toggleDesign), title: " " + strings("选取元素"))
        follow = button("rectangle.righthalf.inset.filled", "跟随 Stars 窗口", #selector(toggleFollow))
        follow.contentTintColor = blue
        back.isEnabled = false; forward.isEnabled = false
        design.isEnabled = false
        address.font = .monospacedSystemFont(ofSize: 12, weight: .medium)
        address.textColor = .white
        address.lineBreakMode = .byTruncatingMiddle
        address.setContentCompressionResistancePriority(.defaultLow, for:.horizontal)
        address.setContentHuggingPriority(.defaultLow, for:.horizontal)
        address.stringValue = origin.isLocalFile ? (config.target as NSString).lastPathComponent : displayURL(origin.first)
        let toolbar = NSStackView(views: docked ? [back, forward, refresh, address, design] : [back, forward, refresh, address, follow, design])
        toolbar.orientation = .horizontal
        toolbar.spacing = 7
        toolbar.alignment = .centerY
        picker.isHidden = true
        renderLanguage()
        status.font = .systemFont(ofSize: 11, weight: .medium)
        status.textColor = muted
        status.lineBreakMode = .byTruncatingTail
        viewport.wantsLayer = true
        viewport.layer?.backgroundColor = NSColor(srgbRed:0.05,green:0.063,blue:0.094,alpha:1).cgColor
        for item in [toolbar, viewport, status] {
            item.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(item)
        }
        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: content.topAnchor, constant:3),
            toolbar.leadingAnchor.constraint(equalTo:content.leadingAnchor, constant:docked ? 9 : 86),
            toolbar.trailingAnchor.constraint(equalTo:content.trailingAnchor, constant:-12),
            toolbar.heightAnchor.constraint(equalToConstant:36),
            viewport.leadingAnchor.constraint(equalTo:content.leadingAnchor),
            viewport.trailingAnchor.constraint(equalTo:content.trailingAnchor),
            viewport.topAnchor.constraint(equalTo:content.topAnchor, constant:44),
            viewport.bottomAnchor.constraint(equalTo:content.bottomAnchor, constant:-28),
            status.leadingAnchor.constraint(equalTo:content.leadingAnchor, constant:12),
            status.trailingAnchor.constraint(equalTo:content.trailingAnchor, constant:-12),
            status.centerYAnchor.constraint(equalTo:content.bottomAnchor, constant:-14)
        ])
        if docked { syncVisibility() } else {
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps:true)
        }
        load()
        // EOF is also the crash watchdog. The pipe cannot be inherited by
        // other app sessions and never requires polling or a listening socket.
        DispatchQueue.global(qos:.userInitiated).async { [weak self] in
            while let line = readLine() {
                guard let update = try? JSONDecoder().decode(PreviewUpdate.self, from: Data(line.utf8)) else { continue }
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    if let index = update.language {
                        self.strings = PreviewLanguage(index)
                        self.renderLanguage()
                    }
                    if let bounds = update.bounds { self.position(bounds) }
                }
            }
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }

    private func displayURL(_ url: URL) -> String {
        guard var parts = URLComponents(url:url, resolvingAgainstBaseURL:false) else { return "" }
        parts.query = nil; parts.fragment = nil
        if origin.isLocalFile { return (parts.path as NSString).lastPathComponent }
        return parts.string ?? ""
    }

    private func syncVisibility() {
        guard docked else { return }
        let foreground = NSWorkspace.shared.frontmostApplication?.processIdentifier
        if let rect = lastBounds, rect[2] >= 300, rect[3] >= 110,
           foreground == getppid() || foreground == getpid() {
            window.level = .floating
            window.orderFront(nil)
        } else { window.orderOut(nil) }
    }

    private func position(_ bounds: [Double]) {
        guard bounds.count == 4, bounds.allSatisfy(\.isFinite), let primary = NSScreen.screens.first else { return }
        lastBounds = bounds
        if docked {
            if bounds[2] >= 300, bounds[3] >= 110 {
                let rect = NSRect(x:bounds[0], y:primary.frame.maxY-bounds[1]-bounds[3], width:bounds[2], height:bounds[3])
                window.setFrame(rect.integral, display:true, animate:false)
            }
            syncVisibility()
            return
        }
        guard linked, bounds[2] > 1, bounds[3] > 1 else { return }
        let main = NSRect(x:bounds[0], y:primary.frame.maxY-bounds[1]-bounds[3], width:bounds[2],height:bounds[3])
        let screen = NSScreen.screens.max { a, b in
            let f = a.frame.intersection(main), s = b.frame.intersection(main)
            return f.width * f.height < s.width * s.height
        } ?? primary
        let area = screen.visibleFrame
        let width = min(area.width, max(430, min(900, main.width * 0.46)))
        let height = min(area.height, max(340, main.height-92))
        let wanted = area.maxX - main.maxX > width + 8 ? main.maxX + 8 : main.maxX - width - 12
        let x = max(area.minX, min(area.maxX-width, wanted))
        let y = max(area.minY, min(area.maxY-height, main.maxY - height - 52))
        window.setFrame(NSRect(x:x, y:y, width:width, height:height).integral, display:true, animate:false)
    }

    func windowWillMove(_ notification: Notification) {
        if NSApp.currentEvent?.type == .leftMouseDragged { linked = false; follow.contentTintColor = muted }
    }
    func windowWillStartLiveResize(_ notification: Notification) {
        linked = false; follow.contentTintColor = muted
    }
    @objc private func toggleFollow() {
        linked.toggle()
        follow.contentTintColor = linked ? blue : muted
        if linked, let bounds = lastBounds { position(bounds) }
        message = .text(linked ? "跟随 Stars 主窗口" : "已分离，可自由移动预览窗口")
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationWillTerminate(_ notification: Notification) { cleanup() }
    func windowWillClose(_ notification: Notification) {
        web?.stopLoading()
        NSApp.terminate(nil)
    }
    private func cleanup() {
        if let observer = activationObserver { NSWorkspace.shared.notificationCenter.removeObserver(observer); activationObserver = nil }
        playbackStatus?.invalidate()
        playbackStatus = nil
        player?.pause()
        player = nil
        if let media { try? FileManager.default.removeItem(at:media); self.media = nil }
    }
    private func attach(_ item: NSView) {
        item.frame = viewport.bounds
        item.autoresizingMask = [.width,.height]
        viewport.addSubview(item)
    }

    private func load() {
        let ext = origin.first.pathExtension.lowercased()
        if origin.isLocalFile && (ext == "pdf" || mediaTypes.contains(ext)) {
            refresh.isEnabled = false
            DispatchQueue.global(qos:.userInitiated).async {
                do {
                    if ext == "pdf" {
                        let data = try self.files.data(self.config.target, limit: 128 << 20)
                        guard let pdf = PDFDocument(data:data) else { throw PreviewError.invalid }
                        DispatchQueue.main.async {
                            let view = PDFView()
                            view.delegate = self
                            view.document = pdf
                            view.autoScales = true
                            self.attach(view)
                            self.refresh.isEnabled = true
                            self.message = .pages(pdf.pageCount)
                        }
                    } else {
                        let url = try self.files.media(self.config.target, cache:self.config.scratch)
                        DispatchQueue.main.async {
                            let view = AVPlayerView()
                            self.media = url
                            let asset = AVURLAsset(url:url, options:[AVURLAssetReferenceRestrictionsKey:AVAssetReferenceRestrictions.forbidAll.rawValue])
                            let item = AVPlayerItem(asset:asset)
                            let player = AVPlayer(playerItem:item)
                            self.playbackStatus = item.observe(\.status, options: [.initial,.new]) { [weak self = self] item, _ in
                                if item.status == .failed {
                                    DispatchQueue.main.async { self?.message = .text("无法播放该媒体，请检查文件或编码格式") }
                                }
                            }
                            self.player = player
                            view.player = player
                            view.controlsStyle = .inline
                            self.attach(view)
                            self.refresh.isEnabled = true
                            self.message = .text("本地媒体   ·   使用播放控件开始预览")
                        }
                    }
                } catch {
                    DispatchQueue.main.async { self.refresh.isEnabled = true; self.failure(error) }
                }
            }
        } else {
            loadWeb()
        }
    }

    private func loadWeb() {
        let prefs = WKWebViewConfiguration()
        prefs.websiteDataStore = .nonPersistent()
        prefs.preferences.javaScriptCanOpenWindowsAutomatically = false
        prefs.mediaTypesRequiringUserActionForPlayback = .all
        if origin.isLocalFile {
            prefs.setURLSchemeHandler(LocalScheme(files:files, origin:origin), forURLScheme:"stars-local")
        }
        // Fail closed if the per-origin rules cannot be compiled.
        let ruleID = "stars-preview-" + UUID().uuidString
        let store = WKContentRuleListStore(url: URL(fileURLWithPath: config.scratch))!
        store.compileContentRuleList(forIdentifier:ruleID, encodedContentRuleList:origin.networkPolicy) {
            [weak self] list, error in
            guard let self else { return }
            guard let list else { self.failure(error ?? PreviewError.denied); return }
            prefs.userContentController.add(list)
            store.removeContentRuleList(forIdentifier:ruleID) { _ in }
            let view = WKWebView(frame:self.viewport.bounds, configuration:prefs)
            self.web = view
            view.navigationDelegate = self
            view.uiDelegate = self
            view.allowsBackForwardNavigationGestures = true
            self.attach(view)
            self.picker.web = view
            self.picker.isHidden = true
            self.picker.message = { [weak self] in self?.message = .text($0) }
            self.picker.confirm = { [weak self] text, image in
                guard let self else { return }
                self.setDesign(false)
                self.confirmation = confirmSelection("页面：" + self.address.stringValue + "\n" + text,
                    image: image, window: self.window, cache: self.config.cache, strings: self.strings
                ) { [weak self] message in
                    self?.confirmation = nil
                    self?.message = .text(message)
                }
            }
            self.attach(self.picker)
            view.load(URLRequest(url:self.origin.first))
        }
    }

    private func failure(_ error: Error) {
        message = .failure((error as? PreviewError)?.errorDescription ?? "请确认文件可读取或本机服务正在运行")
    }

    @objc private func goBack() { if web?.canGoBack == true { web?.goBack() } }
    @objc private func goForward() { if web?.canGoForward == true { web?.goForward() } }
    @objc private func reload() {
        if let web { web.reloadFromOrigin(); return }
        guard refresh.isEnabled else { return }
        cleanup()
        viewport.subviews.forEach { $0.removeFromSuperview() }
        load()
    }

    @objc private func toggleDesign() { setDesign(picker.isHidden) }
    private func setDesign(_ enabled: Bool) {
        picker.clear()
        picker.isHidden = !enabled
        design.contentTintColor = enabled ? blue : muted
        design.title = " " + strings(enabled ? "结束选取" : "选取元素")
        message = .text(enabled ? "悬停查看边界，点击元素检查 HTML、计算样式与截图" : "本机预览   ·   选取元素后可加入 Stars 草稿")
    }
    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        setDesign(false)
        design.isEnabled = false
        message = .text("正在加载…")
    }
    private var captured = false
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        if !captured, let path = config.screenshot {
            captured = true
            let options = WKSnapshotConfiguration()
            options.afterScreenUpdates = true
            webView.takeSnapshot(with: options) { image, _ in
                if let data = image?.tiffRepresentation,
                   let png = NSBitmapImageRep(data: data)?.representation(using: .png, properties: [:]) {
                    try? png.write(to: URL(fileURLWithPath: path), options: .withoutOverwriting)
                }
                print("screenshot")
                fflush(stdout)
            }
        }
        if let url = webView.url { address.stringValue = displayURL(url) }
        back.isEnabled = webView.canGoBack
        forward.isEnabled = webView.canGoForward
        design.isEnabled = !origin.isLocalFile || !imageTypes.contains(webView.url?.pathExtension.lowercased() ?? "")
        message = .text(design.isEnabled ? "本机预览   ·   选取元素后可加入 Stars 草稿" : "本地图片")
    }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if (error as NSError).code != NSURLErrorCancelled { failure(error) }
    }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { failure(error) }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { message = .text("页面进程已退出，请刷新") }
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let allowed = origin.allows(action.request.url) && action.targetFrame?.isMainFrame == true && !action.shouldPerformDownload
        decisionHandler(allowed ? .allow : .cancel)
        if !allowed { message = .text("已阻止跨来源导航、嵌入框架或下载") }
    }
    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
                 decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void) {
        decisionHandler(origin.allows(response.response.url) && response.canShowMIMEType ? .allow : .cancel)
    }
    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping ([URL]?) -> Void) {
        completionHandler(nil)
    }
    func webView(_ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
                 initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
                 decisionHandler: @escaping (WKPermissionDecision) -> Void) { decisionHandler(.deny) }
    func pdfViewWillClick(onLink sender: PDFView, with url: URL) {
        message = .text("PDF 中的外部链接已阻止")
    }
}
