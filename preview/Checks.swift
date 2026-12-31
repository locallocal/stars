import Foundation
import JavaScriptCore
import WebKit

// Offline checks only. --offscreen also exercises a live WebKit DOM in memory.
// It never presents a window or sends a network request.
func selfTest() throws {
    func check(_ test: Bool, _ message: String = #function) throws {
        guard test else { throw NSError(domain: "Stars", code: 1, userInfo:[NSLocalizedDescriptionKey:message]) }
    }
    let update = try JSONDecoder().decode(PreviewUpdate.self, from: Data(#"{"language":1}"#.utf8))
    try check(update.bounds == nil, "Language update must not move the preview")
    let fr = PreviewLanguage(update.language)
    try check(fr("关闭预览") == "Fermer l’aperçu" && fr("加入草稿") == "Ajouter au brouillon", "French preview and sheet")
    let en = PreviewLanguage(2)
    try check(en("关闭预览") == "Close Preview", "English menu")
    let pages = PreviewStatus.pages(8)
    try check(pages.render(fr).hasSuffix("8 pages") && PreviewStatus.pages(1).render(fr).hasSuffix("1 page"), "French page counts")
    try check(pages.render(en).hasSuffix("8 pages") && pages.render(PreviewLanguage(5)).hasSuffix("8 Seiten"), "Live status")
    try check(PreviewLanguage(nil)("预览") == "预览" && PreviewLanguage(999)("预览") == "预览", "Unknown language")
    try check(PreviewLanguage.table.values.allSatisfy { $0.count == 5 && !$0.contains("") }, "Missing preview localization")
    if CommandLine.arguments.contains("--offscreen") { try checkWebKit() }
    let manager = FileManager.default
    let dir = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try manager.createDirectory(at:dir, withIntermediateDirectories:false)
    defer { try? manager.removeItem(at:dir) }
    let input = dir.appendingPathComponent("a.md")
    let body = Data("# 星图\n<script>alert(1)</script>".utf8)
    try body.write(to:input)
    let files = try ProjectFiles(root:dir.path)
    try check(try files.data("a.md", limit:1024) == body)
    let html = markdown(String(decoding:body, as:UTF8.self))
    try check(html.contains("<h1>星图</h1>") && !html.contains("<script>"), "Markdown escaping")
    try manager.createSymbolicLink(at:dir.appendingPathComponent("link.md"), withDestinationURL:input)
    try manager.createSymbolicLink(at:dir.appendingPathComponent("symlink"), withDestinationURL:dir)
    for path in ["link.md", "symlink/a.md", "../a.md", "/a.md", ".secret/a.md", "a.md\u{0}.md"] {
        try check((try? files.data(path, limit:1024)) == nil, "unsafe path: \(path)")
    }
    try check((try? files.data("a.md",limit:2)) == nil)
    for target in ["https://example.org","http://localhost.evil","http://foo@localhost","file:///etc/passwd"] {
        try check((try? Origin(target)) == nil, "remote origin")
    }
    let local = try Origin("http://localhost:5173/index.html")
    try check(local.allows(URL(string:"http://localhost:5173/app/")))
    try check(!local.allows(URL(string:"http://localhost:5174/")))
    try check(!local.allows(URL(string:"https://localhost:5173/")))
    let context = JSContext()!
    context.evaluateScript("const inspect = function(x,y,capture){\n" + inspectScript + "\n}")
    try check(context.exception == nil, "Design Mode script")
    let scriptCheck = context.evaluateScript("""
    class Element {
      getBoundingClientRect(){ return {left:20, top:10, right:50, bottom:20, width:30,height:10} }
      closest(){ return null }
      matches(){ return false }
      cloneNode(){ return {attributes:[], outerHTML:'<button>Pay</button>'} }
    }
    const el = Object.assign(new Element(),{id:'buy', localName:'button',classList:['primary'],childNodes:[]});
    const innerWidth=100, innerHeight=100, CSS={escape:t=>t}, Node={TEXT_NODE:3};
    const document={elementFromPoint:()=>el,querySelectorAll:()=>[el],querySelector:()=>el};
    const getComputedStyle = el=>({getPropertyValue:key=>'flex'});
    const hover=inspect(0.3,0.15,false), info=inspect(0.3,0.15,true);
    el.closest=()=>el;
    hover.label === '<button.primary>' && hover.rect[0] === 0.2 && info.selector === '#buy' &&
      info.css.includes('display: flex') && info.html.includes('Pay') && info.masks.length === 1 &&
      inspect(0.3,0.15,true) === null;
    """)
    try check(context.exception == nil && scriptCheck?.toBool() == true, "Design Mode selector, style and masks")
    let store = WKContentRuleListStore(url: dir)!
    for item in [local, try Origin("docs/页面.md"), try Origin("http://[::1]:9000")] {
        let key = UUID().uuidString
        var finished = false
        var valid = false
        store.compileContentRuleList(forIdentifier:key, encodedContentRuleList:item.networkPolicy) { list, error in
            valid = list != nil && error == nil; if let error { print(error) }
            store.removeContentRuleList(forIdentifier:key) { _ in finished = true }
        }
        let deadline = Date(timeIntervalSinceNow:5)
        while !finished && Date() < deadline { RunLoop.main.run(until:Date(timeIntervalSinceNow:0.01)) }
        try check(valid, "Unable to compile WebKit network restrictions")
    }
}

// Test the production script in its isolated content world. A solid cyan
// rectangle over a contrasting background detects blank or miscropped images.
private final class OffscreenFixture: NSObject, WKNavigationDelegate {
    var loaded = false
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { loaded = true }
}

private func checkWebKit() throws {
    func fail(_ text: String) -> NSError {
        NSError(domain: "Stars.WebKit", code: 1, userInfo: [NSLocalizedDescriptionKey: text])
    }
    func waitFor(_ label: String, _ ready: () -> Bool) throws {
        let deadline = Date(timeIntervalSinceNow: 8)
        while !ready(), Date() < deadline { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01)) }
        guard ready() else { throw fail("Timed out waiting for \(label)") }
    }
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    let web = WKWebView(frame: NSRect(x: 0, y: 0, width: 400, height: 240), configuration: config)
    let fixture = OffscreenFixture()
    web.navigationDelegate = fixture
    web.loadHTMLString("""
    <!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
    <style>body{background:#171f39}button{position:absolute;left:64px;top:48px;width:160px;height:64px;
    background:rgb(56,189,248);color:black;border:0;padding:0;appearance:none}</style>
    <button class="primary" id="buy" data-marker="do-not-forward">Pay</button>
    """, baseURL: nil)
    try waitFor("offline page") { fixture.loaded }
    var result: Result<Any, Error>?
    web.callAsyncJavaScript(inspectScript, arguments: ["x": 0.3, "y": 0.3, "capture": true],
                            in: nil, in: .world(name: "dev.stars.preview.design")) { result = $0 }
    try waitFor("element inspector") { result != nil }
    guard let data = try result?.get() as? [String: Any], data["selector"] as? String == "#buy",
          data["label"] as? String == "<button.primary>", let masks = data["masks"] as? [[Double]], masks.isEmpty,
          let html = data["html"] as? String, html.contains("Pay"), !html.contains("do-not-forward"),
          let css = data["css"] as? String, css.contains("background-color: rgb(56, 189, 248)"),
          let box = data["rect"] as? [Double], box.count == 4 else {
        throw fail("Unexpected element selection: \(String(describing:result))")
    }
    let rect = NSRect(x: box[0]*400, y: box[1]*240, width: box[2]*400, height: box[3]*240)
    guard rect == NSRect(x:64, y:48, width:160, height:64) else { throw fail("Incorrect DOM bounds: \(rect)") }
    let capture = WKSnapshotConfiguration()
    capture.rect = rect
    capture.snapshotWidth = 160
    capture.afterScreenUpdates = true
    var image: NSImage?
    var completed = false
    web.takeSnapshot(with: capture) { snapshot, _ in image = snapshot; completed = true }
    try waitFor("cropped snapshot") { completed }
    guard let image, image.size == rect.size, let tiff = image.tiffRepresentation,
          let bitmap = NSBitmapImageRep(data: tiff), let bytes = bitmap.representation(using: .png, properties: [:]),
          !bytes.isEmpty, bitmap.pixelsWide >= 160, bitmap.pixelsHigh >= 64 else {
        throw fail("Expected a visible cyan 160 × 64 element screenshot")
    }
    for x in [8, bitmap.pixelsWide - 9] {
        for y in [8, bitmap.pixelsHigh - 9] {
            guard let pixel = bitmap.colorAt(x: x, y: y)?.usingColorSpace(.sRGB),
                  pixel.alphaComponent > 0.95, pixel.blueComponent > 0.8,
                  pixel.greenComponent > 0.6, pixel.redComponent < 0.35 else {
                throw fail("Missing cyan pixel at \(x), \(y)")
            }
        }
    }
    print("Offscreen WebKit: #buy DOM, computed style, \(bitmap.pixelsWide) × \(bitmap.pixelsHigh) crop, \(bytes.count) PNG bytes")
}
