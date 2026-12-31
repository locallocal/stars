import BackgroundTasks
import Foundation
import Security
import UserNotifications

typealias Payload = [String: Any]
struct Problem: LocalizedError {
  var message: String
  init(_ message: String) { self.message = message }
  var errorDescription: String? { message }
}

private enum Credentials {
  static var base: Payload {
    [
      kSecClass as String: kSecClassGenericPassword,
      kSecAttrService as String: "dev.stars.companion.v1",
      kSecAttrSynchronizable as String: false,
    ]
  }
  static func item(_ host: String) -> Payload {
    var query = base
    query[kSecAttrAccount as String] = host
    return query
  }
  static func all() throws -> [String] {
    var query = base
    query[kSecMatchLimit as String] = kSecMatchLimitAll
    query[kSecReturnAttributes as String] = true
    var value: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &value)
    if status == errSecItemNotFound { return [] }
    guard status == errSecSuccess, let rows = value as? [Payload] else {
      throw Problem(deviceText("请解锁设备以使用钥匙串"))
    }
    return rows.compactMap { $0[kSecAttrAccount as String] as? String }.sorted()
  }
  static func token(_ host: String) throws -> String {
    var query = item(host)
    query[kSecReturnData as String] = true
    var value: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &value) == errSecSuccess,
      let data = value as? Data, let token = String(data: data, encoding: .utf8)
    else { throw Problem(deviceText("请重新配对此主机")) }
    return token
  }
  static func save(_ token: String, host: String) throws {
    let query = item(host)
    let changes: Payload = [
      kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
      kSecValueData as String: Data(token.utf8),
    ]
    var status = SecItemUpdate(query as CFDictionary, changes as CFDictionary)
    if status == errSecItemNotFound {
      status = SecItemAdd(query.merging(changes) { _, new in new } as CFDictionary, nil)
    }
    guard status == errSecSuccess else { throw Problem(deviceText("无法保存主机凭据")) }
  }
  static func remove(_ host: String) throws {
    let status = SecItemDelete(item(host) as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else { throw Problem(deviceText("移除凭据失败")) }
  }
}

private final class NoRedirects: NSObject, URLSessionTaskDelegate {
  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }
}

// Bundled strings only. Server messages and events remain opaque.
private let deviceStrings: [String: [String: String]] = {
  guard let url = Bundle.main.url(forResource: "native", withExtension: "json", subdirectory: "web"),
    let data = try? Data(contentsOf: url),
    let values = try? JSONDecoder().decode([String: [String: String]].self, from: data)
  else { return [:] }
  return values
}()

private var interfaceLanguage: String {
  UserDefaults.standard.string(forKey: "language") ?? "zh-CN"
}

func deviceText(_ source: String) -> String {
  deviceStrings[interfaceLanguage]?[source] ?? source
}

@MainActor final class Device {
  static let shared = Device()
  static let job = "dev.stars.companion.refresh"
  private let settings = UserDefaults.standard
  var speechLanguage: String { deviceStrings[interfaceLanguage]?["speech"] ?? "zh-CN" }
  private var enabled: Bool { settings.bool(forKey: "alerts") }
  private let session: URLSession = {
    let config = URLSessionConfiguration.ephemeral
    config.httpShouldSetCookies = false
    config.urlCache = nil
    config.urlCredentialStorage = nil
    config.timeoutIntervalForResource = 25
    config.timeoutIntervalForRequest = 15
    return URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
  }()
  func request(_ kind: String, host: String, payload: Payload) async throws -> Payload {
    if kind == "hosts" {
      return ["origins": try Credentials.all(), "enabled": enabled, "language": interfaceLanguage]
    }
    if kind == "language" {
      guard let code = payload["language"] as? String, deviceStrings[code] != nil
      else { throw Problem(deviceText("不支持的请求")) }
      settings.set(code, forKey: "language")
      return ["language": code]
    }
    if kind == "alerts" {
      let enable = payload["enabled"] as? Bool == true
      if enable {
        guard
          try await UNUserNotificationCenter.current().requestAuthorization(options: [
            .alert, .sound,
          ])
        else {
          throw Problem(deviceText("请在系统设置中开启通知"))
        }
      }
      settings.set(enable, forKey: "alerts")
      for origin in try Credentials.all() { settings.removeObject(forKey: "seen:" + origin) }
      schedule()
      return [:]
    }
    guard let parts = URLComponents(string: host), parts.scheme == "https",
      parts.host?.isEmpty == false,
      parts.user == nil, parts.password == nil, parts.path.isEmpty, parts.query == nil,
      parts.fragment == nil
    else { throw Problem(deviceText("请使用 HTTPS 主机根地址")) }
    if kind == "forget" {
      try Credentials.remove(host)
      settings.removeObject(forKey: "seen:" + host)
      return [:]
    }
    guard ["pair", "state", "action"].contains(kind), let url = URL(string: host + "/api/" + kind)
    else {
      throw Problem(deviceText("不支持的请求"))
    }
    var request = URLRequest(url: url)
    request.setValue("application/json", forHTTPHeaderField: "Accept")
    if kind != "pair" {
      request.setValue(
        "Bearer " + (try Credentials.token(host)), forHTTPHeaderField: "Authorization")
    }
    if kind != "state" {
      request.httpMethod = "POST"
      request.httpBody = try JSONSerialization.data(withJSONObject: payload)
      request.setValue("application/json", forHTTPHeaderField: "Content-Type")
    }
    let (data, response) = try await session.data(for: request)
    guard let http = response as? HTTPURLResponse, data.count <= 4_194_304,
      let result = try JSONSerialization.jsonObject(with: data) as? Payload
    else { throw Problem(deviceText("工作台响应无效")) }
    guard (200..<300).contains(http.statusCode), result["error"] == nil,
      result["ok"] as? Bool != false
    else { throw Problem(result["error"] as? String ?? deviceText("请求被拒绝")) }
    if kind == "pair" {
      guard let token = result["token"] as? String, !token.isEmpty else { throw Problem(deviceText("配对失败")) }
      try Credentials.save(token, host: host)
      settings.removeObject(forKey: "seen:" + host)
      return ["host": result["host"] as? String ?? host]
    }
    if kind == "state", let feed = result["feed"] as? [Payload] { await notify(feed, host: host) }
    return result
  }
  private func notify(_ feed: [Payload], host: String) async {
    guard enabled else { return }
    let key = "seen:" + host
    let ids = feed.compactMap { item -> String? in
      guard let id = item["id"] as? String, let kind = item["kind"] as? String, kind != "bot" else {
        return nil
      }
      return kind + ":" + id
    }
    let seen = settings.stringArray(forKey: key)
    settings.set(ids, forKey: key)
    guard let old = seen, let first = ids.first(where: { !old.contains($0) }) else { return }
    let content = UNMutableNotificationContent()
    content.title = first.hasPrefix("done:") ? deviceText("Stars · 任务完成") : deviceText("Stars · 新动态")
    content.body = deviceText("点按查看工作台更新")
    content.sound = .default
    try? await UNUserNotificationCenter.current().add(
      UNNotificationRequest(identifier: host, content: content, trigger: nil))
  }
  func schedule() {
    let scheduler = BGTaskScheduler.shared
    scheduler.cancel(taskRequestWithIdentifier: Self.job)
    guard enabled else { return }
    let job = BGAppRefreshTaskRequest(identifier: Self.job)
    job.earliestBeginDate = Date(timeIntervalSinceNow: 900)
    try? scheduler.submit(job)
  }
  func background(_ task: BGTask) {
    schedule()
    let work = Task { @MainActor in
      for host in (try? Credentials.all()) ?? [] {
        if Task.isCancelled || !enabled { break }
        _ = try? await request("state", host: host, payload: [:])
      }
      task.setTaskCompleted(success: !Task.isCancelled)
    }
    task.expirationHandler = { work.cancel() }
  }
}
