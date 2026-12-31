import BackgroundTasks
import UIKit
import UserNotifications
import WebKit

@main
final class App: UIResponder, UIApplicationDelegate, UNUserNotificationCenterDelegate {
  weak var controller: Companion?
  func application(
    _ app: UIApplication,
    didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    BGTaskScheduler.shared.register(forTaskWithIdentifier: Device.job, using: .main) { task in
      Task { @MainActor in Device.shared.background(task) }
    }
    UNUserNotificationCenter.current().delegate = self
    return true
  }
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    completionHandler([.list, .banner])
  }
  func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    controller?.web?.evaluateJavaScript("window.starsFocus?.()")
    completionHandler()
  }
}

final class Scene: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  let controller = Companion()
  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions
  ) {
    guard let scene = scene as? UIWindowScene else { return }
    (UIApplication.shared.delegate as? App)?.controller = controller
    window = UIWindow(windowScene: scene)
    window?.rootViewController = controller
    window?.makeKeyAndVisible()
  }
  func sceneDidEnterBackground(_ scene: UIScene) {
    controller.voice.stop()
    Device.shared.schedule()
  }
}

final class Companion: UIViewController, WKScriptMessageHandler, WKNavigationDelegate {
  let voice = Voice()
  private(set) var web: WKWebView?
  private let index = Bundle.main.url(
    forResource: "index", withExtension: "html", subdirectory: "web")
  override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }
  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = UIColor(red: 11 / 255, green: 13 / 255, blue: 20 / 255, alpha: 1)
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    config.userContentController.add(self, name: "stars")
    let shell = WKWebView(frame: view.bounds, configuration: config)
    shell.isOpaque = false
    shell.scrollView.contentInsetAdjustmentBehavior = .never
    shell.navigationDelegate = self
    shell.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(shell)
    web = shell
    if let index {
      shell.loadFileURL(index, allowingReadAccessTo: index.deletingLastPathComponent())
    }
  }
  func webView(
    _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
    decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    decisionHandler(
      action.targetFrame?.isMainFrame == true && action.request.url == index ? .allow : .cancel)
  }
  func userContentController(
    _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    guard message.frameInfo.isMainFrame, let index, web?.url == index,
      let raw = message.body as? String, raw.utf8.count <= 65536,
      let args = try? JSONSerialization.jsonObject(with: Data(raw.utf8)) as? Payload,
      let id = args["id"] as? Int, let kind = args["kind"] as? String,
      let host = args["host"] as? String, let payload = args["payload"] as? Payload
    else { return }
    if kind == "voice" {
      voice.start { [weak self] text, error in self?.reply(id, ["text": text ?? ""], error) }
    } else if kind == "cancelVoice" {
      voice.stop()
      reply(id, [:], nil)
    } else {
      Task {
        do {
          reply(id, try await Device.shared.request(kind, host: host, payload: payload), nil)
        } catch { reply(id, [:], error.localizedDescription) }
      }
    }
  }
  private func reply(_ id: Int, _ value: Payload, _ error: String?) {
    let args: Payload = ["id": id, "reply": value, "err": (error as Any?) ?? NSNull()]
    web?.callAsyncJavaScript(
      "window.starsResult(id,reply,err)", arguments: args, in: nil, in: .page,
      completionHandler: nil)
  }
}
