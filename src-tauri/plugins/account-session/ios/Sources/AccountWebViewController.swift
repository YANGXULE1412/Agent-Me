import Foundation
import Network
import Tauri
import UIKit
import WebKit

struct MobileAccountSessionSpec {
  let providerId: String
  let providerName: String
  let uuid: String
  let alias: String
  let autoAlias: Bool
  let entryUrl: String
  let allowedHosts: [String]
  let proxyUrl: String?
  let timezone: String?
  let timezoneInitScript: String?
  let switchSeq: UInt64
  let viewInstanceId: UInt64
  let isColdStart: Bool
}

final class LegacyCookieVault {
  static let shared = LegacyCookieVault()

  private struct StoredCookie: Codable {
    let name: String
    let value: String
    let domain: String
    let path: String
    let secure: Bool
    let httpOnly: Bool
    let sameSite: String?
    let expiresAt: Double?
  }

  private let lock = NSLock()
  private let baseDir: URL

  private init() {
    let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
      ?? FileManager.default.temporaryDirectory
    baseDir = appSupport.appendingPathComponent("maam_ios16_profiles", isDirectory: true)
    try? FileManager.default.createDirectory(at: baseDir, withIntermediateDirectories: true)
  }

  private func fileUrl(for uuid: String) -> URL {
    let clean = uuid.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    return baseDir.appendingPathComponent("\(clean).json")
  }

  func listProfileUuids() -> [String] {
    lock.lock()
    defer { lock.unlock() }
    guard let entries = try? FileManager.default.contentsOfDirectory(
      at: baseDir,
      includingPropertiesForKeys: nil,
      options: [.skipsHiddenFiles]
    ) else {
      return []
    }
    return entries.compactMap { url -> String? in
      guard url.pathExtension.lowercased() == "json" else { return nil }
      let stem = url.deletingPathExtension().lastPathComponent.lowercased()
      return UUID(uuidString: stem) != nil ? stem : nil
    }
  }

  func hasProfile(uuid: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return FileManager.default.fileExists(atPath: fileUrl(for: uuid).path)
  }

  func loadCookies(uuid: String) -> [HTTPCookie] {
    lock.lock()
    defer { lock.unlock() }
    return loadCookiesLocked(uuid: uuid)
  }

  private func loadCookiesLocked(uuid: String) -> [HTTPCookie] {
    guard let data = try? Data(contentsOf: fileUrl(for: uuid)),
          let items = try? JSONDecoder().decode([StoredCookie].self, from: data) else {
      return []
    }
    let now = Date().timeIntervalSince1970
    var result: [HTTPCookie] = []
    for item in items {
      if let exp = item.expiresAt, exp <= now {
        continue
      }
      var props: [HTTPCookiePropertyKey: Any] = [
        .name: item.name,
        .value: item.value,
        .domain: item.domain,
        .path: item.path.isEmpty ? "/" : item.path,
      ]
      if let exp = item.expiresAt {
        props[.expires] = Date(timeIntervalSince1970: exp)
      }
      if item.secure {
        props[.secure] = "TRUE"
      }
      if item.httpOnly {
        props[HTTPCookiePropertyKey("HttpOnly")] = "TRUE"
      }
      if let ss = item.sameSite?.lowercased() {
        if ss == "lax" {
          props[.sameSitePolicy] = HTTPCookieStringPolicy.sameSiteLax
        } else if ss == "strict" {
          props[.sameSitePolicy] = HTTPCookieStringPolicy.sameSiteStrict
        }
      }
      if let cookie = HTTPCookie(properties: props) {
        result.append(cookie)
      }
    }
    return result
  }

  func saveCookies(uuid: String, cookies: [HTTPCookie]) {
    lock.lock()
    defer { lock.unlock() }
    saveCookiesLocked(uuid: uuid, cookies: cookies)
  }

  private func saveCookiesLocked(uuid: String, cookies: [HTTPCookie]) {
    let now = Date().timeIntervalSince1970
    let items: [StoredCookie] = cookies.compactMap { cookie in
      if let exp = cookie.expiresDate, exp.timeIntervalSince1970 <= now {
        return nil
      }
      var sameSite: String? = nil
      if let ss = cookie.sameSitePolicy?.rawValue.lowercased(), ss == "lax" || ss == "strict" {
        sameSite = ss
      }
      return StoredCookie(
        name: cookie.name,
        value: cookie.value,
        domain: cookie.domain.lowercased(),
        path: cookie.path.isEmpty ? "/" : cookie.path,
        secure: cookie.isSecure,
        httpOnly: cookie.isHTTPOnly,
        sameSite: sameSite,
        expiresAt: cookie.expiresDate?.timeIntervalSince1970
      )
    }
    try? FileManager.default.createDirectory(at: baseDir, withIntermediateDirectories: true)
    if let data = try? JSONEncoder().encode(items) {
      try? data.write(to: fileUrl(for: uuid), options: .atomic)
    }
  }

  func mergeAndSaveCookies(uuid: String, incoming: [HTTPCookie], replaceConflicts: [(String, String)]) {
    lock.lock()
    defer { lock.unlock() }
    var merged = loadCookiesLocked(uuid: uuid).filter { old in
      let oldName = old.name
      let oldDom = old.domain.lowercased()
      if replaceConflicts.contains(where: { $0.0 == oldName && $0.1 == oldDom }) {
        return false
      }
      return !incoming.contains(where: {
        $0.name == oldName && $0.domain.lowercased() == oldDom && $0.path == old.path
      })
    }
    merged.append(contentsOf: incoming)
    saveCookiesLocked(uuid: uuid, cookies: merged)
  }

  func deleteProfile(uuid: String) {
    lock.lock()
    defer { lock.unlock() }
    try? FileManager.default.removeItem(at: fileUrl(for: uuid))
  }
}

final class AccountSessionCoordinator {
  static let shared = AccountSessionCoordinator()

  private let lock = NSLock()
  private var eventChannel: Channel?
  private var latestSwitchSeq: UInt64 = 0
  private var activeSpec: MobileAccountSessionSpec?
  private weak var controllerRef: AccountWebViewController?

  private init() {}

  func setEventChannel(_ channel: Channel) {
    lock.lock()
    eventChannel = channel
    lock.unlock()
  }

  func attachController(_ vc: AccountWebViewController) {
    lock.lock()
    controllerRef = vc
    lock.unlock()
  }

  func detachController(_ vc: AccountWebViewController) {
    lock.lock()
    if controllerRef === vc {
      controllerRef = nil
    }
    lock.unlock()
  }

  func beginSession(_ spec: MobileAccountSessionSpec) -> AccountWebViewController? {
    lock.lock()
    defer { lock.unlock() }
    if spec.switchSeq < latestSwitchSeq {
      return nil
    }
    latestSwitchSeq = spec.switchSeq
    activeSpec = spec
    return controllerRef
  }

  func isCurrent(_ switchSeq: UInt64, _ viewInstanceId: UInt64) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let cur = activeSpec else { return false }
    return latestSwitchSeq == switchSeq
      && cur.switchSeq == switchSeq
      && cur.viewInstanceId == viewInstanceId
  }

  func isUuidActive(_ uuid: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return activeSpec?.uuid.lowercased() == uuid.lowercased()
  }

  func activeWebViewIfMatching(uuid: String) -> WKWebView? {
    lock.lock()
    let matched = activeSpec?.uuid.lowercased() == uuid.lowercased()
    let vc = matched ? controllerRef : nil
    lock.unlock()
    return vc?.currentMainWebView
  }

  func markCommittedAndReveal(_ switchSeq: UInt64, title: String) {
    lock.lock()
    let cur = activeSpec
    let vc = controllerRef
    let valid = cur != nil && latestSwitchSeq == switchSeq && cur?.switchSeq == switchSeq
    lock.unlock()
    guard valid, let spec = cur else { return }
    vc?.revealCommittedSession(switchSeq: spec.switchSeq, viewInstanceId: spec.viewInstanceId, title: title)
  }

  func invalidateAndClose(_ nextSeq: UInt64) -> AccountWebViewController? {
    lock.lock()
    defer { lock.unlock() }
    if nextSeq < latestSwitchSeq {
      return nil
    }
    latestSwitchSeq = nextSeq
    activeSpec = nil
    return controllerRef
  }

  func hostMatchesAllowed(_ url: URL?, allowedHosts: [String]) -> Bool {
    guard let url = url,
          let scheme = url.scheme?.lowercased(),
          scheme == "https",
          let host = url.host?.lowercased(),
          !host.isEmpty else {
      return false
    }
    if allowedHosts.contains("*") {
      return true
    }
    return allowedHosts.contains { allowed in
      let clean = allowed.lowercased()
      return host == clean || host.hasSuffix(".\(clean)")
    }
  }

  func isGoogleOAuthHost(_ url: URL?) -> Bool {
    guard let host = url?.host?.lowercased() else { return false }
    return host == "accounts.google.com" || host.hasSuffix(".accounts.google.com")
  }

  func isGoogleAuthSupportHost(_ url: URL?) -> Bool {
    guard let host = url?.host?.lowercased() else { return false }
    let hosts = [
      "accounts.google.com",
      "accounts.youtube.com",
      "myaccount.google.com",
      "consent.google.com",
      "oauth2.googleapis.com",
      "gds.google.com",
      "apis.google.com",
      "ssl.gstatic.com",
      "www.gstatic.com",
    ]
    return hosts.contains { target in
      host == target || host.hasSuffix(".\(target)")
    }
  }

  private func sendEvent(switchSeq: UInt64, viewInstanceId: UInt64, _ payload: JsonObject) {
    lock.lock()
    let valid = activeSpec != nil
      && latestSwitchSeq == switchSeq
      && activeSpec?.switchSeq == switchSeq
      && activeSpec?.viewInstanceId == viewInstanceId
    let ch = valid ? eventChannel : nil
    lock.unlock()
    ch?.send(.dictionary(payload))
  }

  func emitPageCommitVisible(spec: MobileAccountSessionSpec, url: String) {
    sendEvent(switchSeq: spec.switchSeq, viewInstanceId: spec.viewInstanceId, [
      "kind": "pageCommitVisible",
      "providerId": spec.providerId,
      "uuid": spec.uuid,
      "switchSeq": spec.switchSeq,
      "viewInstanceId": spec.viewInstanceId,
      "url": url,
    ])
  }

  func emitIdentityDetected(
    spec: MobileAccountSessionSpec,
    identity: String,
    softIdentity: String? = nil,
    agentName: String? = nil,
    avatarUrl: String?,
    quotaText: String?,
    quotaPercent: Int?,
    quotaDetailJson: String?
  ) {
    var payload: JsonObject = [
      "kind": "identityDetected",
      "providerId": spec.providerId,
      "uuid": spec.uuid,
      "switchSeq": spec.switchSeq,
      "viewInstanceId": spec.viewInstanceId,
      "identity": identity,
    ]
    if let softIdentity = softIdentity, !softIdentity.isEmpty { payload["softIdentity"] = softIdentity }
    if let agentName = agentName, !agentName.isEmpty { payload["agentName"] = agentName }
    if let avatarUrl = avatarUrl, !avatarUrl.isEmpty { payload["avatarUrl"] = avatarUrl }
    if let quotaText = quotaText, !quotaText.isEmpty { payload["quotaText"] = quotaText }
    if let quotaPercent = quotaPercent { payload["quotaPercent"] = quotaPercent }
    if let quotaDetailJson = quotaDetailJson, !quotaDetailJson.isEmpty {
      payload["quotaDetailJson"] = quotaDetailJson
    }
    sendEvent(switchSeq: spec.switchSeq, viewInstanceId: spec.viewInstanceId, payload)
  }

  func emitSessionLoggedOut(spec: MobileAccountSessionSpec) {
    sendEvent(switchSeq: spec.switchSeq, viewInstanceId: spec.viewInstanceId, [
      "kind": "sessionLoggedOut",
      "providerId": spec.providerId,
      "uuid": spec.uuid,
      "switchSeq": spec.switchSeq,
      "viewInstanceId": spec.viewInstanceId,
    ])
  }

  func emitSessionFailed(spec: MobileAccountSessionSpec, reason: String) {
    lock.lock()
    let valid = activeSpec != nil
      && latestSwitchSeq == spec.switchSeq
      && activeSpec?.switchSeq == spec.switchSeq
      && activeSpec?.viewInstanceId == spec.viewInstanceId
    let ch = valid ? eventChannel : nil
    if valid {
      activeSpec = nil
    }
    lock.unlock()
    ch?.send(.dictionary([
      "kind": "sessionFailed",
      "switchSeq": spec.switchSeq,
      "viewInstanceId": spec.viewInstanceId,
      "reason": reason,
    ]))
  }

  func emitExternalAuthUnavailable(spec: MobileAccountSessionSpec, reason: String, url: String? = nil) {
    var payload: JsonObject = [
      "kind": "externalAuthUnavailable",
      "switchSeq": spec.switchSeq,
      "viewInstanceId": spec.viewInstanceId,
      "reason": reason,
    ]
    if let url = url, !url.isEmpty {
      payload["url"] = url
    }
    sendEvent(switchSeq: spec.switchSeq, viewInstanceId: spec.viewInstanceId, payload)
  }

  func emitActivityClosed(spec: MobileAccountSessionSpec) {
    lock.lock()
    if latestSwitchSeq == spec.switchSeq && activeSpec?.viewInstanceId == spec.viewInstanceId {
      activeSpec = nil
    }
    let ch = eventChannel
    lock.unlock()
    ch?.send(.dictionary([
      "kind": "activityClosed",
      "switchSeq": spec.switchSeq,
      "viewInstanceId": spec.viewInstanceId,
    ]))
  }

  func emitOAuthCallback(_ url: String) {
    let trimmed = url.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return }
    lock.lock()
    let ch = eventChannel
    lock.unlock()
    ch?.send(.dictionary([
      "kind": "oauthCallback",
      "url": trimmed,
    ]))
  }

  func emitRecreateRequested(previousSwitchSeq: UInt64, providerId: String? = nil, uuid: String? = nil) {
    lock.lock()
    let ch = eventChannel
    lock.unlock()
    var payload: [String: Any] = [
      "kind": "recreateRequested",
      "previousSwitchSeq": previousSwitchSeq,
    ]
    if let providerId { payload["providerId"] = providerId }
    if let uuid { payload["uuid"] = uuid }
    ch?.send(.dictionary(payload))
  }
}

final class AccountWebViewController: UIViewController, WKNavigationDelegate, WKUIDelegate {
  private var currentSpec: MobileAccountSessionSpec
  private var committedSent = false
  private var failedBeforeCommit = false
  private var consecutiveLoggedOutCount = 0
  private var capturedTypedIdentity: String = ""
  private var probeTimer: Timer?
  private var mainProbe: UUID?
  private var popupProbe: UUID?
  private var nextRoutineProbe: TimeInterval = 0
  private var memoryWarningUntil: TimeInterval = 0
  private var staleResetDone = false
  private var hasConfirmedAuth = false

  private let headerView = UIView()
  private let backButton = UIButton(type: .system)
  private let titleLabel = UILabel()
  private let reloadButton = UIButton(type: .system)
  private let spinner = UIActivityIndicatorView(style: .medium)
  private let contentContainer = UIView()

  private let popupContainer = UIView()
  private let popupHeader = UIView()
  private let popupDomainLabel = UILabel()
  private let popupCloseButton = UIButton(type: .system)
  private let popupWebSlot = UIView()

  private var mainWebView: WKWebView?
  private var popupWebView: WKWebView?

  var currentMainWebView: WKWebView? { mainWebView }

  private static let safariUserAgent =
    "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1"

  init(initialSpec: MobileAccountSessionSpec) {
    self.currentSpec = initialSpec
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("init(coder:) has not been implemented")
  }

  private var pendingDismissOnAppear = false

  override func viewDidLoad() {
    super.viewDidLoad()
    setupUI()
    bindSessionSpec(currentSpec)
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    if pendingDismissOnAppear {
      pendingDismissOnAppear = false
      dismiss(animated: true)
    }
  }

  private func dismissSafely() {
    if isBeingPresented || view.window == nil {
      pendingDismissOnAppear = true
    } else {
      dismiss(animated: true)
    }
  }

  override func didReceiveMemoryWarning() {
    super.didReceiveMemoryWarning()
    memoryWarningUntil = ProcessInfo.processInfo.systemUptime + 60
  }

  deinit {
    probeTimer?.invalidate()
    AccountSessionCoordinator.shared.detachController(self)
  }

  private func setupUI() {
    let chrome = AccountSessionPlugin.shellBackgroundColor()
    view.backgroundColor = chrome

    headerView.backgroundColor = chrome
    headerView.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(headerView)

    let separator = UIView()
    separator.backgroundColor = .separator
    separator.translatesAutoresizingMaskIntoConstraints = false
    headerView.addSubview(separator)

    backButton.titleLabel?.font = .systemFont(ofSize: 15, weight: .medium)
    backButton.addTarget(self, action: #selector(handleBackTapped), for: .touchUpInside)
    backButton.translatesAutoresizingMaskIntoConstraints = false
    headerView.addSubview(backButton)

    titleLabel.font = .systemFont(ofSize: 15, weight: .semibold)
    titleLabel.textColor = .label
    titleLabel.textAlignment = .center
    titleLabel.lineBreakMode = .byTruncatingMiddle
    titleLabel.translatesAutoresizingMaskIntoConstraints = false
    headerView.addSubview(titleLabel)

    spinner.hidesWhenStopped = true
    spinner.translatesAutoresizingMaskIntoConstraints = false
    headerView.addSubview(spinner)

    reloadButton.titleLabel?.font = .systemFont(ofSize: 14, weight: .medium)
    reloadButton.addTarget(self, action: #selector(handleReloadTapped), for: .touchUpInside)
    reloadButton.translatesAutoresizingMaskIntoConstraints = false
    headerView.addSubview(reloadButton)

    contentContainer.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(contentContainer)

    popupContainer.isHidden = true
    popupContainer.backgroundColor = .systemBackground
    popupContainer.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(popupContainer)

    popupHeader.backgroundColor = chrome
    popupHeader.translatesAutoresizingMaskIntoConstraints = false
    popupContainer.addSubview(popupHeader)

    popupDomainLabel.font = .systemFont(ofSize: 13, weight: .medium)
    popupDomainLabel.textColor = .secondaryLabel
    popupDomainLabel.lineBreakMode = .byTruncatingMiddle
    popupDomainLabel.translatesAutoresizingMaskIntoConstraints = false
    popupHeader.addSubview(popupDomainLabel)

    popupCloseButton.titleLabel?.font = .systemFont(ofSize: 14, weight: .medium)
    popupCloseButton.addTarget(self, action: #selector(handleClosePopupTapped), for: .touchUpInside)
    popupCloseButton.translatesAutoresizingMaskIntoConstraints = false
    popupHeader.addSubview(popupCloseButton)

    popupWebSlot.translatesAutoresizingMaskIntoConstraints = false
    popupContainer.addSubview(popupWebSlot)

    for button in [backButton, reloadButton, popupCloseButton] {
      button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
      button.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    }

    NSLayoutConstraint.activate([
      headerView.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
      headerView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      headerView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      headerView.heightAnchor.constraint(equalToConstant: 46),

      separator.leadingAnchor.constraint(equalTo: headerView.leadingAnchor),
      separator.trailingAnchor.constraint(equalTo: headerView.trailingAnchor),
      separator.bottomAnchor.constraint(equalTo: headerView.bottomAnchor),
      separator.heightAnchor.constraint(equalToConstant: 0.5),

      backButton.leadingAnchor.constraint(equalTo: headerView.safeAreaLayoutGuide.leadingAnchor, constant: 12),
      backButton.centerYAnchor.constraint(equalTo: headerView.centerYAnchor),

      reloadButton.trailingAnchor.constraint(equalTo: headerView.safeAreaLayoutGuide.trailingAnchor, constant: -12),
      reloadButton.centerYAnchor.constraint(equalTo: headerView.centerYAnchor),

      spinner.trailingAnchor.constraint(equalTo: reloadButton.leadingAnchor, constant: -8),
      spinner.centerYAnchor.constraint(equalTo: headerView.centerYAnchor),

      titleLabel.leadingAnchor.constraint(greaterThanOrEqualTo: backButton.trailingAnchor, constant: 8),
      titleLabel.trailingAnchor.constraint(lessThanOrEqualTo: spinner.leadingAnchor, constant: -8),
      titleLabel.centerXAnchor.constraint(equalTo: headerView.centerXAnchor),
      titleLabel.centerYAnchor.constraint(equalTo: headerView.centerYAnchor),

      contentContainer.topAnchor.constraint(equalTo: headerView.bottomAnchor),
      contentContainer.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      contentContainer.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      contentContainer.bottomAnchor.constraint(equalTo: view.bottomAnchor),

      popupContainer.topAnchor.constraint(equalTo: headerView.bottomAnchor),
      popupContainer.leadingAnchor.constraint(equalTo: view.leadingAnchor),
      popupContainer.trailingAnchor.constraint(equalTo: view.trailingAnchor),
      popupContainer.bottomAnchor.constraint(equalTo: view.bottomAnchor),

      popupHeader.topAnchor.constraint(equalTo: popupContainer.topAnchor),
      popupHeader.leadingAnchor.constraint(equalTo: popupContainer.leadingAnchor),
      popupHeader.trailingAnchor.constraint(equalTo: popupContainer.trailingAnchor),
      popupHeader.heightAnchor.constraint(equalToConstant: 44),

      popupDomainLabel.leadingAnchor.constraint(equalTo: popupHeader.safeAreaLayoutGuide.leadingAnchor, constant: 12),
      popupDomainLabel.centerYAnchor.constraint(equalTo: popupHeader.centerYAnchor),
      popupDomainLabel.trailingAnchor.constraint(lessThanOrEqualTo: popupCloseButton.leadingAnchor, constant: -8),

      popupCloseButton.trailingAnchor.constraint(equalTo: popupHeader.safeAreaLayoutGuide.trailingAnchor, constant: -12),
      popupCloseButton.centerYAnchor.constraint(equalTo: popupHeader.centerYAnchor),

      popupWebSlot.topAnchor.constraint(equalTo: popupHeader.bottomAnchor),
      popupWebSlot.leadingAnchor.constraint(equalTo: popupContainer.leadingAnchor),
      popupWebSlot.trailingAnchor.constraint(equalTo: popupContainer.trailingAnchor),
      popupWebSlot.bottomAnchor.constraint(equalTo: popupContainer.bottomAnchor),
    ])
  }

  func bindSessionSpec(_ spec: MobileAccountSessionSpec) {
    if mainWebView != nil {
      persistLegacyCookiesIfNeeded()
    }
    currentSpec = spec
    mainProbe = nil
    nextRoutineProbe = 0
    committedSent = false
    failedBeforeCommit = false
    pendingDismissOnAppear = false
    consecutiveLoggedOutCount = 0
    capturedTypedIdentity = ""
    staleResetDone = false
    hasConfirmedAuth = false
    backButton.setTitle(AccountSessionLanguage.text("← 返回", "← Back"), for: .normal)
    reloadButton.setTitle(AccountSessionLanguage.text("刷新", "Refresh"), for: .normal)
    popupCloseButton.setTitle(AccountSessionLanguage.text("关闭弹窗", "Close"), for: .normal)
    titleLabel.text = AccountSessionLanguage.localizeTitle("\(spec.providerName) · \(spec.alias)")

    closePopupWebView()
    probeTimer?.invalidate()
    mainWebView?.removeFromSuperview()
    mainWebView = nil

    guard let uuid = UUID(uuidString: spec.uuid) else {
      AccountSessionCoordinator.shared.emitSessionFailed(
        spec: spec,
        reason: AccountSessionLanguage.text("iOS 多资料隔离初始化失败", "Failed to initialize iOS isolated profile")
      )
      dismissSafely()
      return
    }

    let dataStore: WKWebsiteDataStore
    if #available(iOS 17.0, *) {
      let persistentStore = WKWebsiteDataStore(forIdentifier: uuid)
      if let proxyRaw = spec.proxyUrl, !proxyRaw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        if let proxyCfg = Self.buildHttpConnectProxyConfig(raw: proxyRaw) {
          persistentStore.proxyConfigurations = [proxyCfg]
        } else {
          AccountSessionCoordinator.shared.emitSessionFailed(
            spec: spec,
            reason: AccountSessionLanguage.text("账号代理配置无效，已阻止加载页面", "Invalid account proxy configuration; blocked navigation")
          )
          dismissSafely()
          return
        }
      } else {
        persistentStore.proxyConfigurations = []
      }
      dataStore = persistentStore
    } else {
      if let proxyRaw = spec.proxyUrl, !proxyRaw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        AccountSessionCoordinator.shared.emitSessionFailed(
          spec: spec,
          reason: AccountSessionLanguage.text("iOS 17 以下系统不支持独立账号代理，已阻止加载页面", "iOS < 17 does not support per-account proxy; blocked navigation")
        )
        dismissSafely()
        return
      }
      dataStore = WKWebsiteDataStore.nonPersistent()
    }

    let config = WKWebViewConfiguration()
    config.websiteDataStore = dataStore
    config.allowsInlineMediaPlayback = true
    config.preferences.javaScriptCanOpenWindowsAutomatically = true
    if #available(iOS 14.0, *) {
      config.defaultWebpagePreferences.allowsContentJavaScript = true
    } else {
      config.preferences.javaScriptEnabled = true
    }
    if let customScript = customProviderFlagScript(for: spec) {
      config.userContentController.addUserScript(
        WKUserScript(source: customScript, injectionTime: .atDocumentStart, forMainFrameOnly: true)
      )
    }
    config.userContentController.addUserScript(
      WKUserScript(source: Self.hookInitScript, injectionTime: .atDocumentStart, forMainFrameOnly: true)
    )
    if let tzScript = spec.timezoneInitScript, !tzScript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      config.userContentController.addUserScript(
        WKUserScript(source: tzScript, injectionTime: .atDocumentStart, forMainFrameOnly: false)
      )
    }

    let wv = WKWebView(frame: .zero, configuration: config)
    wv.navigationDelegate = self
    wv.uiDelegate = self
    wv.allowsBackForwardNavigationGestures = true
    wv.customUserAgent = Self.safariUserAgent
    wv.translatesAutoresizingMaskIntoConstraints = false
    contentContainer.addSubview(wv)
    NSLayoutConstraint.activate([
      wv.topAnchor.constraint(equalTo: contentContainer.topAnchor),
      wv.leadingAnchor.constraint(equalTo: contentContainer.leadingAnchor),
      wv.trailingAnchor.constraint(equalTo: contentContainer.trailingAnchor),
      wv.bottomAnchor.constraint(equalTo: contentContainer.bottomAnchor),
    ])
    mainWebView = wv

    if let entryUrl = URL(string: spec.entryUrl) {
      spinner.startAnimating()
      if #available(iOS 17.0, *) {
        wv.load(URLRequest(url: entryUrl))
      } else {
        let savedCookies = LegacyCookieVault.shared.loadCookies(uuid: spec.uuid)
        if savedCookies.isEmpty {
          wv.load(URLRequest(url: entryUrl))
        } else {
          let group = DispatchGroup()
          for cookie in savedCookies {
            group.enter()
            dataStore.httpCookieStore.setCookie(cookie) {
              group.leave()
            }
          }
          group.notify(queue: .main) { [weak self, weak wv] in
            guard let self = self, let wv = wv, self.mainWebView === wv else { return }
            guard AccountSessionCoordinator.shared.isCurrent(spec.switchSeq, spec.viewInstanceId) else { return }
            wv.load(URLRequest(url: entryUrl))
          }
        }
      }
    }

    probeTimer = Timer.scheduledTimer(withTimeInterval: 1.1, repeats: true) { [weak self] _ in
      self?.runProbeTick(routine: true)
    }
  }

  private func persistLegacyCookiesIfNeeded() {
    if #available(iOS 17.0, *) {
      return
    }
    guard let cookieStore = mainWebView?.configuration.websiteDataStore.httpCookieStore else {
      return
    }
    let uuid = currentSpec.uuid
    cookieStore.getAllCookies { cookies in
      LegacyCookieVault.shared.saveCookies(uuid: uuid, cookies: cookies)
    }
  }

  func revealCommittedSession(switchSeq: UInt64, viewInstanceId: UInt64, title: String) {
    guard currentSpec.switchSeq == switchSeq, currentSpec.viewInstanceId == viewInstanceId else {
      return
    }
    titleLabel.text = AccountSessionLanguage.localizeTitle(title)
  }

  func closeFromManager() {
    persistLegacyCookiesIfNeeded()
    probeTimer?.invalidate()
    probeTimer = nil
    closePopupWebView()
    mainWebView?.stopLoading()
    if presentingViewController != nil {
      dismissSafely()
    }
  }

  @objc private func handleBackTapped() {
    if !popupContainer.isHidden {
      closePopupWebView()
      return
    }
    persistLegacyCookiesIfNeeded()
    probeTimer?.invalidate()
    probeTimer = nil
    let spec = currentSpec
    AccountSessionCoordinator.shared.emitActivityClosed(spec: spec)
    dismiss(animated: true)
  }

  private func customProviderFlagScript(for spec: MobileAccountSessionSpec) -> String? {
    let builtIns: Set<String> = ["muse", "hark", "momo", "cue", "xiaodou", "dot"]
    guard !builtIns.contains(spec.providerId) else { return nil }
    let host = URL(string: spec.entryUrl)?.host?.lowercased() ?? ""
    if let data = try? JSONSerialization.data(withJSONObject: [host]),
       let arrStr = String(data: data, encoding: .utf8),
       arrStr.count >= 2 {
      let quoted = String(arrStr.dropFirst().dropLast())
      return "window.__maamIsCustom = true; window.__maamCustomHost = \(quoted);\n"
    }
    return "window.__maamIsCustom = true; window.__maamCustomHost = '';\n"
  }

  private func buildProbeScript(for spec: MobileAccountSessionSpec) -> String {
    guard let customScript = customProviderFlagScript(for: spec) else {
      return Self.identityProbeJs
    }
    return customScript + Self.identityProbeJs
  }

  @objc private func handleReloadTapped() {
    if let popup = popupWebView, !popupContainer.isHidden {
      popup.reload()
    } else if failedBeforeCommit {
      spinner.startAnimating()
      let retrySeq = currentSpec.switchSeq
      AccountSessionCoordinator.shared.emitRecreateRequested(
        previousSwitchSeq: retrySeq,
        providerId: currentSpec.providerId,
        uuid: currentSpec.uuid
      )
      DispatchQueue.main.asyncAfter(deadline: .now() + 8.0) { [weak self] in
        guard let self, self.currentSpec.switchSeq == retrySeq, self.failedBeforeCommit else { return }
        self.spinner.stopAnimating()
      }
    } else {
      mainWebView?.reload()
    }
  }

  @objc private func handleClosePopupTapped() {
    closePopupWebView()
  }

  private func closePopupWebView() {
    popupProbe = nil
    popupWebView?.stopLoading()
    popupWebView?.removeFromSuperview()
    popupWebView = nil
    popupContainer.isHidden = true
  }

  func webView(
    _ webView: WKWebView,
    decidePolicyFor navigationAction: WKNavigationAction,
    decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    guard let url = navigationAction.request.url else {
      decisionHandler(.allow)
      return
    }
    let abs = url.absoluteString
    if abs == "about:blank" || abs.hasPrefix("about:srcdoc") || abs.hasPrefix("blob:null/") || abs.hasPrefix("blob:https://") {
      decisionHandler(.allow)
      return
    }
    let scheme = url.scheme?.lowercased() ?? ""
    if scheme == "cue" || scheme == "cuedev" || scheme == "hark-desktop" {
      if webView === popupWebView {
        closePopupWebView()
      }
      AccountSessionCoordinator.shared.emitOAuthCallback(url.absoluteString)
      decisionHandler(.cancel)
      return
    }
    let isMainFrame = navigationAction.targetFrame?.isMainFrame ?? true
    if !isMainFrame {
      decisionHandler((scheme == "https" || scheme == "http" || scheme == "about" || scheme == "blob" || scheme == "data") ? .allow : .cancel)
      return
    }
    if scheme != "https" {
      decisionHandler(.cancel)
      return
    }
    if AccountSessionCoordinator.shared.isGoogleOAuthHost(url) && !currentSpec.allowedHosts.contains("*") {
      if currentSpec.providerId != "muse" {
        if webView === popupWebView {
          closePopupWebView()
        }
        AccountSessionCoordinator.shared.emitExternalAuthUnavailable(
          spec: currentSpec,
          reason: AccountSessionLanguage.text(
            "iOS 内置窗口暂不支持 Google OAuth，请使用 Chrome 登录后导入 Cookie",
            "Google OAuth is unavailable in embedded iOS WebView. Sign in via Chrome and import cookies."
          ),
          url: url.absoluteString
        )
        decisionHandler(.cancel)
        return
      }
    }
    if AccountSessionCoordinator.shared.hostMatchesAllowed(url, allowedHosts: currentSpec.allowedHosts)
      || (currentSpec.providerId == "muse" && AccountSessionCoordinator.shared.isGoogleAuthSupportHost(url)) {
      if webView === popupWebView, let host = url.host {
        popupDomainLabel.text = "🔒 \(host)"
      }
      decisionHandler(.allow)
      return
    }
    decisionHandler(.cancel)
  }

  func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
    if webView === popupWebView { popupProbe = nil }
    guard webView === mainWebView else { return }
    // A callback from the previous document cannot confirm this navigation.
    mainProbe = nil
    nextRoutineProbe = 0
    guard let url = webView.url, url.absoluteString != "about:blank" else { return }
    failedBeforeCommit = false
    if !committedSent && AccountSessionCoordinator.shared.hostMatchesAllowed(url, allowedHosts: currentSpec.allowedHosts) {
      committedSent = true
      AccountSessionCoordinator.shared.emitPageCommitVisible(spec: currentSpec, url: url.absoluteString)
    }
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    if webView === mainWebView {
      spinner.stopAnimating()
      persistLegacyCookiesIfNeeded()
      runProbeTick()
    }
    if currentSpec.providerId == "muse", AccountSessionCoordinator.shared.isGoogleOAuthHost(webView.url) {
      let checkJs = "(() => { const t = (document.body?.innerText || '').toLowerCase(); return t.includes('disallowed_useragent') || t.includes('403. that’s an error') || t.includes(\"403. that's an error\"); })()"
      webView.evaluateJavaScript(checkJs) { [weak self] result, _ in
        guard let self = self, (result as? Bool) == true else { return }
        DispatchQueue.main.async {
          if webView === self.popupWebView {
            self.closePopupWebView()
          }
          AccountSessionCoordinator.shared.emitExternalAuthUnavailable(
            spec: self.currentSpec,
            reason: AccountSessionLanguage.text(
              "Google 安全策略禁止内置页授权，请改用邮箱/验证码登录，或在电脑端登录后同步登录态",
              "Google blocks embedded WebView sign-in. Use email/code login or sync your session from desktop."
            ),
            url: nil
          )
        }
      }
    }
  }

  func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
    handleLoadError(webView, error: error)
  }

  func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
    handleLoadError(webView, error: error)
  }

  private func handleLoadError(_ webView: WKWebView, error: Error) {
    guard webView === mainWebView else { return }
    spinner.stopAnimating()
    let nsErr = error as NSError
    if nsErr.domain == NSURLErrorDomain && nsErr.code == NSURLErrorCancelled {
      return
    }
    if nsErr.domain == "WebKitErrorDomain" && nsErr.code == 102 {
      return
    }
    if !committedSent {
      failedBeforeCommit = true
      AccountSessionCoordinator.shared.emitSessionFailed(
        spec: currentSpec,
        reason: AccountSessionLanguage.text(
          "页面加载失败: \(nsErr.localizedDescription)",
          "Page load failed: \(nsErr.localizedDescription)"
        )
      )
    }
  }

  func webView(
    _ webView: WKWebView,
    createWebViewWith configuration: WKWebViewConfiguration,
    for navigationAction: WKNavigationAction,
    windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    if let target = navigationAction.request.url,
       AccountSessionCoordinator.shared.isGoogleOAuthHost(target),
       !currentSpec.allowedHosts.contains("*"),
       currentSpec.providerId != "muse" {
      AccountSessionCoordinator.shared.emitExternalAuthUnavailable(
        spec: currentSpec,
        reason: AccountSessionLanguage.text(
          "iOS 内置窗口暂不支持 Google OAuth，请使用 Chrome 登录后导入 Cookie",
          "Google OAuth is unavailable in embedded iOS WebView. Sign in via Chrome and import cookies."
        ),
        url: target.absoluteString
      )
      return nil
    }
    closePopupWebView()
    configuration.userContentController.addUserScript(
      WKUserScript(source: Self.hookInitScript, injectionTime: .atDocumentStart, forMainFrameOnly: true)
    )
    if let tzScript = currentSpec.timezoneInitScript, !tzScript.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
      configuration.userContentController.addUserScript(
        WKUserScript(source: tzScript, injectionTime: .atDocumentStart, forMainFrameOnly: false)
      )
    }
    let popup = WKWebView(frame: .zero, configuration: configuration)
    popup.navigationDelegate = self
    popup.uiDelegate = self
    popup.customUserAgent = Self.safariUserAgent
    popup.translatesAutoresizingMaskIntoConstraints = false
    popupWebSlot.addSubview(popup)
    NSLayoutConstraint.activate([
      popup.topAnchor.constraint(equalTo: popupWebSlot.topAnchor),
      popup.leadingAnchor.constraint(equalTo: popupWebSlot.leadingAnchor),
      popup.trailingAnchor.constraint(equalTo: popupWebSlot.trailingAnchor),
      popup.bottomAnchor.constraint(equalTo: popupWebSlot.bottomAnchor),
    ])
    popupWebView = popup
    popupDomainLabel.text = navigationAction.request.url?.host.map { "🔒 \($0)" }
      ?? AccountSessionLanguage.text("登录窗口", "Sign-in window")
    popupContainer.isHidden = false
    return popup
  }

  func webViewDidClose(_ webView: WKWebView) {
    if webView === popupWebView {
      closePopupWebView()
    }
  }

  @available(iOS 15.0, *)
  func webView(
    _ webView: WKWebView,
    requestMediaCapturePermissionFor origin: WKSecurityOrigin,
    initiatedByFrame frame: WKFrameInfo,
    type: WKMediaCaptureType,
    decisionHandler: @escaping (WKPermissionDecision) -> Void
  ) {
    let url = URL(string: "https://\(origin.host)")
    if AccountSessionCoordinator.shared.hostMatchesAllowed(url, allowedHosts: currentSpec.allowedHosts) {
      decisionHandler(.prompt)
    } else {
      decisionHandler(.deny)
    }
  }

  private func runProbeTick(routine: Bool = false) {
    let spec = currentSpec
    let now = ProcessInfo.processInfo.systemUptime
    guard let main = mainWebView, UIApplication.shared.applicationState == .active,
          AccountSessionCoordinator.shared.isCurrent(spec.switchSeq, spec.viewInstanceId) else { return }
    if routine && popupWebView == nil && now < nextRoutineProbe { return }
    // Timer expiry does not cancel a WebKit evaluation. Each document can have one pending request.
    if let popup = popupWebView, !popupContainer.isHidden, popupProbe == nil {
      let request = UUID()
      popupProbe = request
      popup.evaluateJavaScript(buildProbeScript(for: spec)) { [weak self, weak popup] result, _ in
        guard let self = self, self.popupProbe == request else { return }
        self.popupProbe = nil
        guard let popup = popup, self.popupWebView === popup,
              AccountSessionCoordinator.shared.isCurrent(spec.switchSeq, spec.viewInstanceId),
              let jsonStr = result as? String,
              let data = jsonStr.data(using: .utf8),
              let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
          return
        }
        let email = (dict["email"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let typed = (dict["typed"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        if !email.isEmpty {
          self.capturedTypedIdentity = email
        } else if !typed.isEmpty {
          self.capturedTypedIdentity = typed
        }
      }
    }

    guard mainProbe == nil else { return }
    let request = UUID()
    mainProbe = request
    nextRoutineProbe = 0
    main.evaluateJavaScript(buildProbeScript(for: spec)) { [weak self] result, _ in
      guard let self = self, self.mainProbe == request else { return }
      self.mainProbe = nil
      guard AccountSessionCoordinator.shared.isCurrent(spec.switchSeq, spec.viewInstanceId),
            let jsonStr = result as? String,
            let data = jsonStr.data(using: .utf8),
            let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        return
      }
      let metaEmail = (dict["email"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      let typed = (dict["typed"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      let displayName = (dict["displayName"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      let agentName = (dict["agentName"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      if !metaEmail.isEmpty && !((dict["auth"] as? Bool) ?? false) {
        self.capturedTypedIdentity = metaEmail
      } else if !typed.isEmpty {
        self.capturedTypedIdentity = typed
      }
      let isAuth = (dict["auth"] as? Bool) ?? false
      let loggedOut = (dict["loggedOut"] as? Bool) ?? false
      let stale = (dict["staleSession"] as? Bool) ?? false

      if isAuth {
        if self.hasConfirmedAuth && self.consecutiveLoggedOutCount == 0 && self.popupWebView == nil {
          let current = ProcessInfo.processInfo.systemUptime
          self.nextRoutineProbe = current + (current < self.memoryWarningUntil ? 8 : 4)
        }
        self.hasConfirmedAuth = true
        self.consecutiveLoggedOutCount = 0
        self.staleResetDone = false
        self.persistLegacyCookiesIfNeeded()
        let resolvedId = !metaEmail.isEmpty ? metaEmail : self.capturedTypedIdentity
        let avatar = dict["avatar"] as? String
        let quotaText = dict["quotaText"] as? String
        let quotaPct = (dict["quotaPct"] as? NSNumber)?.intValue
        var detailJson: String? = nil
        if let detailObj = dict["quotaDetail"], !(detailObj is NSNull),
           let detailData = try? JSONSerialization.data(withJSONObject: detailObj),
           let str = String(data: detailData, encoding: .utf8) {
          detailJson = str
        }
        AccountSessionCoordinator.shared.emitIdentityDetected(
          spec: spec,
          identity: resolvedId,
          softIdentity: displayName.isEmpty ? nil : displayName,
          agentName: agentName.isEmpty ? nil : agentName,
          avatarUrl: avatar,
          quotaText: quotaText,
          quotaPercent: quotaPct,
          quotaDetailJson: detailJson
        )
      } else if loggedOut {
        self.consecutiveLoggedOutCount += 1
        if self.consecutiveLoggedOutCount >= 2 {
          AccountSessionCoordinator.shared.emitSessionLoggedOut(spec: spec)
          if stale && !self.staleResetDone && self.hasConfirmedAuth && self.capturedTypedIdentity.isEmpty {
            self.staleResetDone = true
            if spec.providerId == "muse", let logoutUrl = URL(string: "https://muse.ai/api/logout") {
              self.mainWebView?.load(URLRequest(url: logoutUrl))
            } else if spec.providerId == "hark", let loginUrl = URL(string: "https://app.hark.com/login") {
              self.mainWebView?.load(URLRequest(url: loginUrl))
            } else if spec.providerId == "cue", let loginUrl = URL(string: "https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcue") {
              self.mainWebView?.load(URLRequest(url: loginUrl))
            }
          }
          self.hasConfirmedAuth = false
        }
      } else {
        self.consecutiveLoggedOutCount = 0
      }
    }
  }

  @available(iOS 17.0, *)
  private static func buildHttpConnectProxyConfig(raw: String) -> ProxyConfiguration? {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    guard let url = URL(string: trimmed),
          url.scheme?.lowercased() == "http",
          let host = url.host,
          !host.isEmpty,
          ["127.0.0.1", "localhost", "::1"].contains(host.lowercased()),
          url.user == nil,
          url.password == nil,
          url.query == nil,
          url.fragment == nil,
          url.path.isEmpty || url.path == "/" else {
      return nil
    }
    let portVal = UInt16(url.port ?? 80)
    guard let nwPort = NWEndpoint.Port(rawValue: portVal) else {
      return nil
    }
    let endpoint = NWEndpoint.hostPort(host: NWEndpoint.Host(host), port: nwPort)
    return ProxyConfiguration(httpCONNECTProxy: endpoint)
  }

  private static let hookInitScript = #"""
(() => {
  try {
    if (location.protocol !== 'https:') return;
    if (window !== window.top) return;
    if (window.__maamNetHooked) return;
    window.__maamNetHooked = true;
    const initHost = (location.hostname || '').toLowerCase();
    const isPrimaryHost = Boolean(window.__maamIsCustom) || initHost === 'muse.ai' || initHost.endsWith('.muse.ai') || initHost === 'app.hark.com' || initHost.endsWith('.hark.com') || initHost === 'cue.im' || initHost.endsWith('.cue.im') || initHost === 'manus.im' || initHost.endsWith('.manus.im') || initHost === 'doubao.com' || initHost.endsWith('.doubao.com') || initHost === 'chatgpt.com' || initHost.endsWith('.chatgpt.com');
    const authCheck = window.__maamAuthCheck || { status: 'unknown', checkedAt: 0, inflight: false };
    window.__maamAuthCheck = authCheck;
    const markAuthInvalid = () => {
      authCheck.status = 'invalid';
      authCheck.checkedAt = Date.now();
      window.__maamQuota = null;
      window.__maamQuotaDetail = null;
      try {
        localStorage.removeItem('__maam_cached_quota__');
        localStorage.removeItem('__maam_cached_quota_detail_v2__');
      } catch (_) {}
    };
    const markAuthOk = () => {
      authCheck.status = 'ok';
      authCheck.checkedAt = Date.now();
    };
    const setQuota = (text, pct) => {
      if (!text) return;
      const cleanPct = typeof pct === 'number' && Number.isFinite(pct) ? Math.max(0, Math.min(100, Math.round(pct))) : null;
      const obj = { text: String(text).slice(0, 48), pct: cleanPct };
      window.__maamQuota = obj;
      try { localStorage.setItem('__maam_cached_quota__', JSON.stringify(obj)); } catch (_) {}
    };
    const saveDetail = (detail) => {
      if (!detail || !detail.planLabel) return;
      detail.observedAtMs = Date.now();
      window.__maamQuotaDetail = detail;
      try { localStorage.setItem('__maam_cached_quota_detail_v2__', JSON.stringify(detail)); } catch (_) {}
      const rem = typeof detail.planUsedPercent === 'number' ? Math.max(0, Math.min(100, 100 - detail.planUsedPercent)) : null;
      setQuota(detail.planValue || detail.planLabel, rem);
    };
    const formatHarkReset = (iso) => {
      if (!iso || typeof iso !== 'string') return null;
      const d = new Date(iso);
      if (Number.isNaN(d.getTime())) return null;
      const pad = (n) => String(n).padStart(2, '0');
      const hhmm = pad(d.getHours()) + ':' + pad(d.getMinutes());
      const now = new Date();
      const diffDays = Math.round((new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() - new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()) / 86400000);
      if (diffDays === 0) return '今天 ' + hhmm + ' 重置';
      if (diffDays === 1) return '明天 ' + hhmm + ' 重置';
      return (d.getMonth() + 1) + '月' + d.getDate() + '日 ' + hhmm + ' 重置';
    };
    const mapHarkSub = (node) => {
      if (!(location.hostname || '').toLowerCase().endsWith('hark.com')) return null;
      if (!node || typeof node !== 'object') return null;
      const meters = (node.meters && typeof node.meters === 'object' ? (node.meters.harkTokens || node.meters) : null)
        || (node.harkTokens && typeof node.harkTokens === 'object' ? node.harkTokens : null)
        || (('dailyLimit' in node || 'poolLimit' in node) ? node : null);
      if (meters && typeof meters === 'object' && (typeof meters.dailyLimit === 'number' || typeof meters.poolLimit === 'number')) {
        const rawPlan = (node.plan && node.plan.name) || node.planName || (typeof node.plan === 'string' ? node.plan : '') || '';
        const shortPlan = String(rawPlan).replace(/^hark\s+/i, '').trim();
        const hasDaily = typeof meters.dailyLimit === 'number' && meters.dailyLimit > 0 && typeof meters.dailyUsed === 'number';
        const hasMonthly = typeof meters.poolLimit === 'number' && meters.poolLimit > 0 && typeof meters.poolUsed === 'number';
        if (hasDaily || hasMonthly) {
          const dailyPct = hasDaily ? Math.max(0, Math.min(100, Math.round((meters.dailyUsed / meters.dailyLimit) * 100))) : null;
          const monthlyPct = hasMonthly ? Math.max(0, Math.min(100, Math.round((meters.poolUsed / meters.poolLimit) * 100))) : null;
          if (hasDaily) {
            return {
              planLabel: shortPlan ? (shortPlan + ' · 每日') : '每日上限',
              planValue: '已使用 ' + dailyPct + '%',
              planSubtext: formatHarkReset(meters.dailyResetsAt),
              planUsedPercent: dailyPct,
              extraLabel: hasMonthly ? '每月上限' : null,
              extraValue: hasMonthly ? ('已使用 ' + monthlyPct + '%') : null,
              extraSubtext: hasMonthly ? formatHarkReset(meters.poolResetsAt) : null,
              extraUsedPercent: monthlyPct
            };
          }
          return {
            planLabel: shortPlan ? (shortPlan + ' · 每月') : '每月上限',
            planValue: '已使用 ' + monthlyPct + '%',
            planSubtext: formatHarkReset(meters.poolResetsAt),
            planUsedPercent: monthlyPct,
            extraLabel: null, extraValue: null, extraSubtext: null, extraUsedPercent: null
          };
        }
      }
      return null;
    };
    const mapSub = (node) => {
      if (!node || typeof node !== 'object') return null;
      const harkRes = mapHarkSub(node);
      if (harkRes) return harkRes;
      const s = (node.subscription && typeof node.subscription === 'object' && node.subscription.usage) ? node.subscription : node;
      const u = s.usage;
      if (!u || typeof u !== 'object') return null;
      if (!('state' in u) && !('percentUsed' in u) && !('percent_used' in u) && !('quotaStatus' in u) && !('quota_status' in u)) return null;
      const subType = s.subscriptionType || s.subscription_type || '';
      const tierName = (s.tier && typeof s.tier.name === 'string' && s.tier.name.trim()) || '';
      const planLabel = (typeof s.usageRowLabel === 'string' && s.usageRowLabel.trim()) || (typeof s.usage_row_label === 'string' && s.usage_row_label.trim()) || tierName || (subType === 'PAID' ? '订阅版' : subType === 'FREE' ? '免费版' : '基础额度');
      const rawPct = typeof u.percentUsed === 'number' ? u.percentUsed : u.percent_used;
      const qStatus = u.quotaStatus || u.quota_status || '';
      let planUsedPercent = null;
      if (u.state !== 'UNLIMITED' && typeof rawPct === 'number' && Number.isFinite(rawPct)) {
        planUsedPercent = Math.max(0, Math.min(100, Math.round(rawPct)));
      } else if (qStatus === 'DEPLETED') {
        planUsedPercent = 100;
      }
      const rawVal = (typeof s.usageRowValueLabel === 'string' && s.usageRowValueLabel.trim()) || (typeof s.usage_row_value_label === 'string' && s.usage_row_value_label.trim()) || '';
      const planValue = rawVal || (u.state === 'UNLIMITED' ? '无限额度' : planUsedPercent !== null ? ('已使用 ' + planUsedPercent + '%') : qStatus === 'DEPLETED' ? '已用尽' : '额度充足');
      let planSubtext = (typeof s.statusSubtitle === 'string' && s.statusSubtitle.trim()) || (typeof s.status_subtitle === 'string' && s.status_subtitle.trim()) || null;
      const topupVal = (typeof s.topupRowValueLabel === 'string' && s.topupRowValueLabel.trim()) || (typeof s.topup_row_value_label === 'string' && s.topup_row_value_label.trim()) || '';
      const topupBal = typeof s.topupBalance === 'number' ? s.topupBalance : s.topup_balance;
      const topupTot = typeof s.topupTotal === 'number' ? s.topupTotal : s.topup_total;
      let extraLabel = null, extraValue = null, extraSubtext = null, extraUsedPercent = null;
      if (topupVal || (typeof topupTot === 'number' && topupTot > 0)) {
        extraLabel = (typeof s.topupRowLabel === 'string' && s.topupRowLabel.trim()) || '额外的使用额度';
        if (typeof topupTot === 'number' && topupTot > 0 && typeof topupBal === 'number') {
          extraUsedPercent = Math.max(0, Math.min(100, Math.round(((topupTot - topupBal) / topupTot) * 100)));
        }
        extraValue = topupVal || (extraUsedPercent !== null ? ('已使用 ' + extraUsedPercent + '%') : null);
        extraSubtext = '从不过期';
      }
      return { planLabel, planValue, planSubtext, planUsedPercent, extraLabel, extraValue, extraSubtext, extraUsedPercent };
    };
    const unescapeUnicode = (s) => (typeof s === 'string' && s.includes('\\u')
      ? s.replace(/\\u([0-9a-fA-F]{4})/g, (_, h) => String.fromCharCode(parseInt(h, 16)))
      : s);
    const BAD_API_NAME_RE = /^(?:Meta|Muse|Hark|Cue|ChatGPT|Dot|Doubao|豆包|小豆|User|Account|Profile|Settings|Unknown|Loading|Sign\s*in|Log\s*in|待登录账号|已登录账号|通用|设置)$/i;
    const TASK_PHRASE_RE = /(?:预定任务|智能体功能导览|查看所有|任务导览|^每天|^每周|^每月|^定时|^提醒|^任务\s*\d|^(?:正在|努力|仍在|即将|准备|开始|重新)|^(?:预热|连接|重连|启动|初始化|唤醒|加载|思考|工作|搜索|检索|回复|输入|生成|处理|准备|发送|待命|空闲|休眠|同步|刷新|等待|执行|运行|分析|读取|解析|查询)中$)/i;
    const CHAT_LABEL_RE = /^(?:[(（]\s*\d+\+?\s*[)）]\s*)?(?:聊天|chats?)(?:\s*[(（]\s*\d+\+?\s*[)）])?$/i;
    const CODE_ID_NAME_RE = /(?:Query|Mutation|Fragment|Subscription|Controller|Component|Module|Action|Screen|Route|Dialog|Modal)$/;
    const recordApiName = (raw) => {
      if (typeof raw !== 'string') return;
      const clean = unescapeUnicode(raw).replace(/\s+/g, ' ').trim();
      if (clean.length < 2 || clean.length > 60 || clean.includes('@') || /^https?:\/\//i.test(clean) || /^\d+$/.test(clean)) return;
      if (BAD_API_NAME_RE.test(clean) || TASK_PHRASE_RE.test(clean) || CODE_ID_NAME_RE.test(clean)) return;
      window.__maamApiName = clean;
    };
    const AGENT_NOISE_RE = /^(?:动态|feed|文档|documents|通话|邀请|批准记录|发礼物|送礼物|语音通话|视频通话|更换头像|编辑头像|查看资料|call|invite|approval (?:history|log|records)|send (?:a )?gift|voice call|video call|edit avatar|view profile|空闲中?|待命|在线|离线|已连接|已断开|工作中|思考中|已休眠|休眠中?|忙碌|预热中?|连接中|重连中|初始化中|启动中|唤醒中|idle|ready|online|offline|connected|disconnected|working|thinking|sleeping|busy|warming(?:\s+up)?|initializing|preparing|connecting|reconnecting|waking(?:\s+up)?|starting(?:\s+up)?|standby|active)$/i;
    const AGENT_STATUS_SUFFIX_RE = /(?:[·•]\s*[(（]\s*\d+\+?\s*[)）]\s*(?:聊天|chats?)$|^Muse\s*(?:正在|is\s+)|(?:正在(?:预热|连接|重连|启动|初始化|唤醒|思考|工作)|(?:[·•]\s*)?(?:空闲中|已连接|已断开|预热中|连接中|重连中|休眠中|已休眠|工作中|思考中|初始化中|启动中|唤醒中)|(?:\s*[·•]\s*|\s+(?:is\s+)?)(?:空闲中?|待命|在线|已连接|已断开|工作中|思考中|已休眠|休眠中?|忙碌|预热中|连接中|重连中|初始化中|启动中|唤醒中|idle|ready|online|connected|disconnected|working|thinking|sleeping|busy|warming\s*up|initializing|preparing|connecting|reconnecting|waking(?:\s+up)?|starting\s+up|standby|active))[.…]*$)/i;
    const recordAgentName = (raw) => {
      if (typeof raw !== 'string') return;
      const clean = unescapeUnicode(raw).replace(/\s+/g, ' ').trim();
      if (!clean || clean.length > 40 || clean.includes('@') || /^https?:\/\//i.test(clean) || /^\d+$/.test(clean)) return;
      if (/[，。！？：；、,.!?:;\n\r]/.test(clean)) return;
      if (BAD_API_NAME_RE.test(clean) || TASK_PHRASE_RE.test(clean) || CHAT_LABEL_RE.test(clean) || AGENT_NOISE_RE.test(clean) || AGENT_STATUS_SUFFIX_RE.test(clean)) return;
      window.__maamAgentName = clean;
    };
    window.__maamRecordAgentName = recordAgentName;
    const BAD_EMAIL_RE = /^(?:support|privacy|help|legal|press|noreply|no-reply|info|security|contact|abuse|feedback|sales|terms|hello|team|admin)@/i;
    const EMAIL_STRICT_RE = /^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$/;
    const recordEmail = (raw) => {
      if (typeof raw !== 'string') return;
      const clean = raw.trim().toLowerCase();
      if (EMAIL_STRICT_RE.test(clean) && !BAD_EMAIL_RE.test(clean) && !clean.endsWith('@example.com')) {
        window.__maamApiEmail = clean;
      }
    };
    const inspectNode = (node, depth, skipSub) => {
      if (!node || typeof node !== 'object' || depth > 8) return;
      if (Array.isArray(node)) {
        for (let i = 0; i < node.length && i < 20; i++) inspectNode(node[i], depth + 1, skipSub);
        return;
      }
      for (const ek of ['email', 'user_email', 'userEmail', 'contact_email', 'primary_email']) {
        if (typeof node[ek] === 'string' && node[ek].includes('@')) recordEmail(node[ek]);
      }
      for (const nk of ['display_name', 'displayName', 'full_name', 'fullName', 'preferred_username']) {
        if (typeof node[nk] === 'string') recordApiName(node[nk]);
      }
      for (const ak of ['hatchName', 'hatch_name', 'companionName', 'companion_name', 'agentName', 'agent_name', 'characterName', 'character_name', 'museName', 'muse_name']) {
        if (typeof node[ak] === 'string') recordAgentName(node[ak]);
      }
      let nextSkip = Boolean(skipSub);
      if (!nextSkip) {
        const mapped = mapSub(node);
        if (mapped) { saveDetail(mapped); nextSkip = true; }
      }
      const keys = Object.keys(node);
      for (let i = 0; i < keys.length && i < 32; i++) {
        const v = node[keys[i]];
        if (v && typeof v === 'object') inspectNode(v, depth + 1, nextSkip);
      }
    };
    const inspectText = (txt) => {
      if (typeof txt !== 'string' || txt.length < 2 || txt.length > 400000) return;
      if (/email|user_id|userId|viewer|profile|account/i.test(txt)) {
        const keyedNameRe = /\\?"(?:display_name|displayName|full_name|fullName|preferred_username)\\?"\s*:\s*\\?"((?:[^"\\]|\\u[0-9a-fA-F]{4}){2,96})\\?"/g;
        let nm;
        while ((nm = keyedNameRe.exec(txt)) !== null) recordApiName(nm[1]);
      }
      if (/hatch|companion|character|agent|museName|muse_name/i.test(txt)) {
        const keyedAgentRe = /\\?"(?:hatchName|hatch_name|companionName|companion_name|agentName|agent_name|characterName|character_name|museName|muse_name)\\?"\s*:\s*\\?"((?:[^"\\]|\\u[0-9a-fA-F]{4}){1,96})\\?"/g;
        let am;
        while ((am = keyedAgentRe.exec(txt)) !== null) recordAgentName(am[1]);
      }
      if (!/percent_used|percentUsed|quota_status|quotaStatus|usage_row_value_label|usageRowValueLabel|email|credits|billing|subscription|harkTokens|dailyLimit|poolLimit|meters|displayName|display_name|hatch|companion|character|museName|muse_name|agentName|agent_name/i.test(txt)) return;
      try { inspectNode(JSON.parse(txt), 0, false); return; } catch (_) {}
      const lines = txt.split('\n');
      for (let i = 0; i < lines.length && i < 200; i++) {
        const idx = lines[i].indexOf(':');
        if (idx > 0 && idx < 12) {
          const rest = lines[i].slice(idx + 1).trim();
          if (rest.startsWith('{') || rest.startsWith('[')) {
            try { inspectNode(JSON.parse(rest), 0, false); } catch (_) {}
          }
        }
      }
    };
    window.__maamInspectText = inspectText;
    const origFetch = window.fetch;
    if (isPrimaryHost && typeof origFetch === 'function') {
      window.fetch = function(...args) {
        const reqUrl = typeof args[0] === 'string' ? args[0] : (args[0] && args[0].url) || '';
        const p = origFetch.apply(this, args);
        p.then((res) => {
          try {
            const parsedUrl = new URL(reqUrl || '', location.origin);
            const path = (parsedUrl.origin === location.origin || parsedUrl.hostname === 'api.manus.im') ? parsedUrl.pathname : '';
            if (res.status === 401 && (path.startsWith('/api/') || parsedUrl.hostname === 'api.manus.im')) {
              if (initHost.endsWith('muse.ai') && path !== '/api/auth/check' && path !== '/api/client-version') {
                if (typeof window.__maamVerifySession === 'function') window.__maamVerifySession(true);
              } else {
                markAuthInvalid();
              }
            } else if (res.ok && (path === '/api/client-version' || path === '/api/auth/check' || path === '/api/profile' || path === '/api/billing/summary' || path === '/user.v1.UserService/UserInfo' || path.startsWith('/agents.v1.AgentsService/') || path.startsWith('/api/chat'))) markAuthOk();
            const ct = (res.headers && res.headers.get('content-type')) || '';
            if (res.ok && !ct.includes('event-stream') && (ct.includes('json') || ct.includes('text'))) {
              res.clone().text().then(inspectText).catch(() => {});
            }
          } catch (_) {}
        }).catch(() => {});
        return p;
      };
    }
    window.__maamVerifySession = async (force) => {
      if (authCheck.inflight || typeof origFetch !== 'function') return;
      const now = Date.now();
      if (!force && authCheck.checkedAt && now - authCheck.checkedAt < 12000) return;
      authCheck.inflight = true;
      try {
        if (initHost.endsWith('muse.ai')) {
          const r1 = await origFetch.call(window, '/api/client-version', { credentials: 'same-origin', cache: 'no-store' });
          if (r1 && r1.status === 401) { markAuthInvalid(); return; }
          if (r1 && r1.ok) {
            const r2 = await origFetch.call(window, '/api/auth/check', { method: 'POST', credentials: 'include', cache: 'no-store' });
            if (r2 && (r2.status === 401 || r2.status === 403)) { markAuthInvalid(); return; }
            if (r2 && r2.ok) { markAuthOk(); return; }
          }
        } else if (initHost.endsWith('hark.com')) {
          const r = await origFetch.call(window, '/api/profile', { credentials: 'include', cache: 'no-store' });
          if (r && r.status === 401) { markAuthInvalid(); return; }
          if (r && r.ok) { r.clone().text().then(inspectText).catch(() => {}); markAuthOk(); return; }
        } else if (initHost === 'cue.im' || initHost.endsWith('.cue.im') || initHost === 'manus.im' || initHost.endsWith('.manus.im')) {
          const mTok = (document.cookie || '').match(/(?:^|;\s*)(?:cue_session_id|session_id)=([^;]+)/);
          const tok = mTok ? decodeURIComponent(mTok[1]).trim() : '';
          if (!tok) { markAuthInvalid(); return; }
          const r = await origFetch.call(window, 'https://api.manus.im/user.v1.UserService/UserInfo', {
            method: 'POST',
            credentials: 'include',
            cache: 'no-store',
            headers: {
              'Content-Type': 'application/json',
              'Connect-Protocol-Version': '1',
              'x-product-name': 'manus-agents',
              'x-client-type': 'web',
              authorization: 'Bearer ' + tok
            },
            body: '{}'
          });
          if (r && (r.status === 401 || r.status === 403)) { markAuthInvalid(); return; }
          if (r && r.ok) {
            const j = await r.json().catch(() => null);
            if (j && j.userId) {
              if (typeof j.email === 'string' && j.email.includes('@')) window.__maamApiEmail = j.email.trim().toLowerCase();
              markAuthOk();
              return;
            }
            markAuthInvalid();
            return;
          }
        } else if (initHost === 'doubao.com' || initHost.endsWith('.doubao.com')) {
          const r = await origFetch.call(window, 'https://www.doubao.com/passport/account/info/v2/?aid=1068172', { credentials: 'include', cache: 'no-store' });
          if (r && (r.status === 401 || r.status === 403)) { markAuthInvalid(); return; }
          if (r && r.ok) {
            const j = await r.json().catch(() => null);
            const uid = j && j.data && j.data.user_id_str ? String(j.data.user_id_str).trim() : '';
            if (j && j.message === 'success' && uid) {
              const nm = String(j.data.screen_name || j.data.name || j.data.mobile || '').trim();
              if (nm) window.__maamApiEmail = nm;
              markAuthOk();
              return;
            }
            markAuthInvalid();
            return;
          }
        }
        authCheck.checkedAt = Date.now();
      } catch (_) { authCheck.checkedAt = Date.now(); } finally { authCheck.inflight = false; }
    };
    const capture = (el) => {
      if (!el || typeof el.value !== 'string') return;
      const v = el.value.trim();
      if (/^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$/.test(v)) {
        window.__maamTypedIdentity = v.toLowerCase();
        try { sessionStorage.setItem('__maam_typed_identity__', window.__maamTypedIdentity); } catch (_) {}
      }
    };
    document.addEventListener('input', (e) => capture(e.target), true);
    document.addEventListener('change', (e) => capture(e.target), true);
    document.addEventListener('submit', () => document.querySelectorAll('input').forEach(capture), true);
  } catch (_) {}
})();
"""#

  private static let identityProbeJs = #"""
(() => {
  try {
    // Momo uses the same URL before and after sign-in. Ignore messages and unrelated forms.
    if (location.origin === 'https://hey-momo.com' && !window.__maamIsCustom) {
      const visible = selector => Array.from(document.querySelectorAll(selector))
        .some(el => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden');
      const loggedOut = visible('main.login.signin');
      const auth = !loggedOut && visible('.thread-body form.composer textarea.field');
      return JSON.stringify({
        auth, loggedOut, email: '', displayName: '', agentName: '', typed: '',
      });
    }
    document.querySelectorAll('input').forEach((el) => {
      const v = (el.value || '').trim();
      if (/^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$/.test(v)) {
        window.__maamTypedIdentity = v.toLowerCase();
      }
    });
    let typed = window.__maamTypedIdentity || '';
    try { typed = typed || sessionStorage.getItem('__maam_typed_identity__') || ''; } catch (_) {}
    const host = (location.hostname || '').toLowerCase();
    const path = (location.pathname || '').toLowerCase();
    const isMetaCenter = host === 'accountscenter.meta.com';
    const isCustom = Boolean(window.__maamIsCustom);
    const customHost = (window.__maamCustomHost || '').toLowerCase();
    const matchesDomain = (h, d) => Boolean(d) && (h === d || h.endsWith('.' + d));
    const baseDomain = (h) => {
      const parts = (h || '').split('.').filter(Boolean);
      return parts.length >= 2 ? parts.slice(-2).join('.') : h;
    };
    const customBase = isCustom ? baseDomain(customHost) : '';
    const isPrimary = isCustom
      ? (matchesDomain(host, customHost) || matchesDomain(host, customBase))
      : (host === 'muse.ai' || host.endsWith('.muse.ai') || host === 'app.hark.com' || host.endsWith('.hark.com') || host === 'cue.im' || host.endsWith('.cue.im') || host === 'manus.im' || host.endsWith('.manus.im') || host === 'doubao.com' || host.endsWith('.doubao.com') || host === 'chatgpt.com' || host.endsWith('.chatgpt.com'));
    const isExtLogin =
      host === 'meta.com' || host.endsWith('.meta.com') ||
      host === 'facebook.com' || host.endsWith('.facebook.com') ||
      host === 'appleid.apple.com' ||
      (isCustom && (
        matchesDomain(host, 'auth.openai.com') ||
        matchesDomain(host, 'auth0.openai.com') ||
        matchesDomain(host, 'accounts.anthropic.com') ||
        matchesDomain(host, 'accounts.x.ai') ||
        matchesDomain(host, 'login.microsoftonline.com') ||
        matchesDomain(host, 'login.live.com') ||
        matchesDomain(host, 'accounts.google.com')
      ));
    const unescapeUnicode = (s) => (typeof s === 'string' && s.includes('\\u')
      ? s.replace(/\\u([0-9a-fA-F]{4})/g, (_, h) => String.fromCharCode(parseInt(h, 16)))
      : s);
    const loginInputs = document.querySelectorAll('input[type="email"], input[type="password"], input[type="tel"], input[autocomplete="one-time-code"], input[autocomplete*="email" i], input[inputmode="email"], input[inputmode="numeric"], input[name*="email" i], input[name*="phone" i], input[name*="code" i], input[name*="otp" i], input[id*="email" i], input[id*="code" i], input[id*="otp" i], input[maxlength="1"], input[maxlength="6"], input[placeholder*="邮箱"], input[placeholder*="手机"], input[placeholder*="验证码"], input[placeholder*="email" i], input[placeholder*="phone" i], input[placeholder*="code" i], input[aria-label*="邮箱"], input[aria-label*="验证码"], input[aria-label*="email" i], input[aria-label*="code" i]');
    const hasLoginInput = Array.from(loginInputs).some((i) => !i.disabled && !i.readOnly && i.getBoundingClientRect().width > 20);
    const activeEl = document.activeElement;
    const hasFocusedInput = Boolean(activeEl && activeEl.tagName === 'INPUT' && !activeEl.disabled && !activeEl.readOnly);
    const isComposerVisible = (el) => {
      if (!el || el.isConnected === false || el.tagName === 'INPUT' || el.disabled || el.readOnly || el.hidden) return false;
      if (el.getAttribute && (el.getAttribute('aria-hidden') === 'true' || el.getAttribute('aria-disabled') === 'true' || el.getAttribute('aria-readonly') === 'true')) return false;
      const r = el.getBoundingClientRect();
      if (!(r.width > 120 && r.height >= 16)) return false;
      let cur = el;
      for (let d = 0; cur && d < 8; d++) {
        if (cur.hidden || (cur.getAttribute && cur.getAttribute('aria-hidden') === 'true')) return false;
        try {
          const st = getComputedStyle(cur);
          if (st && (st.display === 'none' || st.visibility === 'hidden' || st.visibility === 'collapse' || parseFloat(st.opacity) < 0.05)) return false;
        } catch (_) {}
        cur = cur.parentElement;
      }
      return r;
    };
    let composerCenterX = 0;
    const hasComposer = Array.from(document.querySelectorAll('textarea, [contenteditable="true"], [contenteditable="plaintext-only"], [contenteditable=""], [role="textbox"]')).some((el) => {
      const r = isComposerVisible(el);
      if (!r) return false;
      composerCenterX = r.left + r.width / 2;
      return true;
    });
    const bodyText = (document.body && document.body.innerText) || '';
    const bad = /^(support|privacy|help|legal|press|noreply|no-reply|info|security|contact|abuse|feedback|sales|terms|hello|team|admin)@/i;
    const providerMail = /@(?:[a-z0-9-]+\.)?(?:muse\.ai|hark\.com|cue\.im|manus\.im|meta\.com|facebook\.com)$/i;
    const appendRawEmails = (raw, out) => {
      if (typeof raw !== 'string' || !raw.includes('@')) return;
      // Start at a token boundary so long inline media is scanned only once.
      const address = /(?:^|[^a-zA-Z0-9._%+-])([a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,})/g;
      let match;
      while ((match = address.exec(raw)) !== null) out.push(match[1]);
    };
    if (isExtLogin) {
      if (isMetaCenter && document.readyState !== 'loading') {
        const matches = [];
        document.querySelectorAll('[data-email],[aria-label*="@"],[title*="@"],a[href^="mailto:"]').forEach((el) => {
          const raw = (el.getAttribute('data-email') || el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('href') || '').replace(/^mailto:/i, '');
          appendRawEmails(raw, matches);
        });
        appendRawEmails(bodyText, matches);
        const cands = matches.map((s) => s.toLowerCase()).filter((s) => !bad.test(s) && !s.endsWith('@example.com'));
        const metaEmail = cands.find((e) => !providerMail.test(e)) || cands[0] || '';
        if (!metaEmail && /Log in to Meta|登录\s*Meta|Create a Meta account|创建\s*Meta\s*账户|Sign up for Meta/i.test(bodyText)) {
          return JSON.stringify({ auth: false, loggedOut: true, staleSession: false, typed, email: '', displayName: '', agentName: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
        }
        const badMetaRe = /^(?:Meta|Accounts\s*Center|Account\s*Center|Meta\s*Accounts\s*Center|账户中心|账号中心|隐私政策|条款|帮助|Settings|设置|Security|Password|Personal\s*details|Manage|Log\s*in|Log\s*out|Create|Continue|Submit|Cancel|Save|Next|Back|Facebook|Instagram|Threads|WhatsApp|Messenger)$/i;
        const codeIdRe = /(?:Query|Mutation|Fragment|Subscription|Controller|Component|Module|Action|Screen|Route|Dialog|Modal)$/;
        const cleanMetaName = (raw) => {
          const s = unescapeUnicode(raw || '').replace(/\s+/g, ' ').trim();
          if (!s || s.length < 2 || s.length > 60 || /@|https?:\/\/|^\d+$/.test(s) || badMetaRe.test(s) || codeIdRe.test(s)) return '';
          return s;
        };
        let metaDisplayName = cleanMetaName(window.__maamApiName || window.__maamMetaJsonName || '');
        if (!metaDisplayName) {
          const metaNameRe = /\\?"(?:display_name|displayName|full_name|fullName|profile_name|profileName|actor_name|actorName|account_name|accountName|user_name|userName)\\?"\s*:\s*\\?"((?:[^"\\]|\\u[0-9a-fA-F]{4}){2,96})\\?"/g;
          for (const sc of document.querySelectorAll('script[type="application/json"], script:not([src])')) {
            const txt = sc.textContent || '';
            if (!txt || txt.length > 400000 || !/display_name|full_name|profile_name|actor_name|viewer|account/i.test(txt)) continue;
            metaNameRe.lastIndex = 0;
            let mm;
            while ((mm = metaNameRe.exec(txt)) !== null) {
              const cand = cleanMetaName(mm[1]);
              if (cand && (!metaEmail || cand.toLowerCase() !== metaEmail.toLowerCase())) {
                metaDisplayName = cand;
                window.__maamMetaJsonName = cand;
                break;
              }
            }
            if (metaDisplayName) break;
          }
        }
        return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed, email: metaEmail, displayName: metaDisplayName, agentName: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
      }
      return JSON.stringify({ auth: false, loggedOut: /^\/(login|signin|signup|auth)\b/.test(path) || hasLoginInput || hasFocusedInput, staleSession: false, typed, email: '', displayName: '', agentName: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
    }
    if (!isPrimary || document.readyState !== 'complete') {
      return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed, email: '', displayName: '', agentName: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
    }
    if (host === 'doubao.com' || host.endsWith('.doubao.com')) {
      if (typeof window.__maamVerifySession === 'function') window.__maamVerifySession();
      if (!window.__maamAuthCheck || window.__maamAuthCheck.status === 'unknown') {
        return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
      }
      if (window.__maamAuthCheck.status === 'invalid') {
        return JSON.stringify({ auth: false, loggedOut: true, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
      }
    }
    if (host === 'cue.im' || host.endsWith('.cue.im')) {
      const hasCueTok = /(?:^|;\s*)(?:cue_session_id|session_id)=[^;]+/.test(document.cookie || '');
      if (path === '/' || path === '') {
        if (!hasCueTok) {
          location.replace('/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=' + encodeURIComponent('https://cue.im/login-success?desktopAgents=1&agentsScheme=cue'));
          return JSON.stringify({ auth: false, loggedOut: true, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
        }
        location.replace('/login-success?desktopAgents=1&agentsScheme=cue');
        return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
      }
    }
    if (/^\/(login|signin|signup|auth|sso|verify-phone)(?:\/|$)/.test(path)) {
      return JSON.stringify({ auth: false, loggedOut: true, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
    }
    const isDomLoginSuspected = (!hasComposer && (hasLoginInput || hasFocusedInput)) || (!hasComposer && /登录或创建账户|登录\s*Muse|Log in to Muse|使用其他账户|Use another account|Log in or sign up|Sign in to|登录以继续|通过\s*Google\s*继续|Continue with Google|通过\s*Apple\s*继续|Continue with Apple|Continue with email|使用邮箱继续|输入验证码|验证码|verification code|enter the code|Enter code|check your email|检查你的邮箱|手机号或邮箱/i.test(bodyText));
    if (isDomLoginSuspected) {
      if (host.endsWith('muse.ai')) {
        const acMuse = window.__maamAuthCheck;
        if (acMuse && acMuse.status === 'ok') {
        } else if (acMuse && acMuse.status === 'invalid') {
          return JSON.stringify({ auth: false, loggedOut: true, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
        } else {
          if (typeof window.__maamVerifySession === 'function') window.__maamVerifySession(true);
          return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
        }
      } else {
        return JSON.stringify({ auth: false, loggedOut: true, staleSession: false, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
      }
    }
    if (!hasComposer && window.__maamAuthCheck && window.__maamAuthCheck.status === 'invalid') {
      const staleSession = !(hasLoginInput || hasFocusedInput || Boolean(typed));
      return JSON.stringify({ auth: false, loggedOut: true, staleSession, typed, email: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
    }
    if (!hasComposer && typeof window.__maamVerifySession === 'function' && !isCustom) {
      window.__maamVerifySession();
    }
    if (!hasComposer && (!window.__maamAuthCheck || window.__maamAuthCheck.status !== 'ok')) {
      const isAccountPath = /^\/(settings|profile|account)\b/i.test(path);
      const authEmails = [];
      if (window.__maamApiEmail) appendRawEmails(String(window.__maamApiEmail), authEmails);
      if (isAccountPath) {
        document.querySelectorAll('[data-email],[aria-label*="@"],[title*="@"],a[href^="mailto:"]').forEach((el) => {
          const raw = (el.getAttribute('data-email') || el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('href') || '').replace(/^mailto:/i, '');
          appendRawEmails(raw, authEmails);
        });
      }
      const hasAuthSignal = authEmails.some((e) => {
        const lower = String(e || '').toLowerCase();
        return lower && !bad.test(lower) && !lower.endsWith('@example.com');
      });
      if (!(isCustom || host.endsWith('chatgpt.com')) || !hasAuthSignal) {
        return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed, email: '', displayName: '', agentName: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
      }
    }
    try {
      if (Array.isArray(self.__next_f)) {
        const nfLen = self.__next_f.length;
        if (window.__maamNextFLen !== nfLen) {
          window.__maamNextFLen = nfLen;
          const keyedNameRe = /\\?"(?:display_name|displayName|full_name|fullName|preferred_username)\\?"\s*:\s*\\?"((?:[^"\\]|\\u[0-9a-fA-F]{4}){2,96})\\?"/g;
          const keyedAgentRe = /\\?"(?:hatchName|hatch_name|companionName|companion_name|agentName|agent_name|characterName|character_name|museName|muse_name)\\?"\s*:\s*\\?"((?:[^"\\]|\\u[0-9a-fA-F]{4}){1,96})\\?"/g;
          for (let i = 0; i < nfLen; i++) {
            const entry = self.__next_f[i];
            const chunkStr = Array.isArray(entry) && typeof entry[1] === 'string' ? entry[1] : (typeof entry === 'string' ? entry : '');
            if (!chunkStr || chunkStr.length > 180000) continue;
            if (/hatch|companion|character|agent|museName|muse_name/i.test(chunkStr)) {
              let am;
              while ((am = keyedAgentRe.exec(chunkStr)) !== null) {
                if (typeof window.__maamRecordAgentName === 'function') window.__maamRecordAgentName(am[1]);
              }
              keyedAgentRe.lastIndex = 0;
            }
            if (!window.__maamNextFName && /user_id|userId|viewer|profile|account|email/i.test(chunkStr)) {
              const nm = keyedNameRe.exec(chunkStr);
              keyedNameRe.lastIndex = 0;
              if (nm && nm[1]) {
                const cn = unescapeUnicode(nm[1]).replace(/\s+/g, ' ').trim();
                const badNextFNameRe = /^(?:Meta|Muse|Hark|Cue|Manus|Doubao|ChatGPT|User|Account|Accounts\s*Center|Settings|Profile|Home|Chat|Loading|Unknown|Privacy|Terms|Help|Avatar|待登录账号|已登录账号|通用|设置)$/i;
                const codeIdRe = /(?:Query|Mutation|Fragment|Subscription|Controller|Component|Module|Action|Screen|Route|Dialog|Modal)$/;
                if (cn.length >= 2 && cn.length <= 60 && !/@|https?:\/\/|^\d+$/.test(cn) && !badNextFNameRe.test(cn) && !codeIdRe.test(cn)) {
                  window.__maamNextFName = cn;
                }
              }
            }
          }
        }
      }
    } catch (_) {}
    const extractAvatar = () => {
      const list = document.querySelectorAll('[data-hatch-media-owner="avatar-layer"], [data-hatch-avatar-host] img, [data-hatch-avatar-host] video, [class*="hatch-avatar"] img, [class*="avatar" i] img');
      for (const el of list) {
        if (el.closest && el.closest('.landing-rebus-avatar-slot, article, figure, [role="log"], [data-message-id], [data-message-author-role], [class*="message-bubble" i], [data-testid*="message" i]')) continue;
        const r = el.getBoundingClientRect();
        if (r.width < 16 || r.height < 16 || r.width > 520) continue;
        try {
          const sw = el.tagName === 'VIDEO' ? el.videoWidth : el.naturalWidth;
          const sh = el.tagName === 'VIDEO' ? el.videoHeight : el.naturalHeight;
          if (!sw || !sh) continue;
          const c = document.createElement('canvas');
          c.width = 72; c.height = 72;
          const ctx = c.getContext('2d');
          if (!ctx) continue;
          const side = Math.min(sw, sh);
          ctx.drawImage(el, (sw - side) / 2, (sh - side) / 2, side, side, 0, 0, 72, 72);
          const px = ctx.getImageData(0, 0, 72, 72).data;
          let vis = 0;
          for (let i = 3; i < px.length; i += 64) { if (px[i] > 12 && ++vis >= 4) break; }
          if (vis < 4) continue;
          const d = c.toDataURL('image/webp', 0.85);
          if (d && d.startsWith('data:image/')) return d;
        } catch (_) {}
      }
      return '';
    };
    if (
      (host === 'app.hark.com' || host.endsWith('.hark.com')) &&
      (!window.__maamQuotaFetchedAt || Date.now() - window.__maamQuotaFetchedAt > 300000) &&
      (!window.__maamQuotaRetryAt || Date.now() >= window.__maamQuotaRetryAt) &&
      !window.__maamHarkQuotaInflight
    ) {
      window.__maamHarkQuotaInflight = true;
      fetch('/api/billing/summary', { credentials: 'include', headers: { Accept: 'application/json' } })
        .then((r) => (r && r.ok ? r.json() : null))
        .then((j) => {
          if (j && typeof j === 'object') {
            window.__maamQuotaFetchedAt = Date.now();
            window.__maamQuotaRetryAt = 0;
            if (typeof window.__maamInspectText === 'function') window.__maamInspectText(JSON.stringify(j));
          } else {
            window.__maamQuotaRetryAt = Date.now() + 15000;
          }
        })
        .catch(() => {
          window.__maamQuotaRetryAt = Date.now() + 15000;
        })
        .finally(() => { window.__maamHarkQuotaInflight = false; });
    }
    let detail = window.__maamQuotaDetail || null;
    if (!detail) {
      try { detail = JSON.parse(localStorage.getItem('__maam_cached_quota_detail_v2__') || 'null'); } catch (_) {}
    }
    if ((!detail || !detail.planLabel) && host.endsWith('hark.com')) {
      const mDaily = bodyText.match(/(?:已使用每日上限的\s*(\d+(?:\.\d+)?)\s*%|(\d+(?:\.\d+)?)\s*%\s*of\s*daily\s*limit\s*used)/i);
      const mMonthly = bodyText.match(/(?:已使用每月上限的\s*(\d+(?:\.\d+)?)\s*%|(\d+(?:\.\d+)?)\s*%\s*of\s*monthly\s*limit\s*used)/i);
      if (mDaily || mMonthly) {
        const dPct = mDaily ? Math.max(0, Math.min(100, Math.round(parseFloat(mDaily[1] || mDaily[2])))) : null;
        const mPct = mMonthly ? Math.max(0, Math.min(100, Math.round(parseFloat(mMonthly[1] || mMonthly[2])))) : null;
        detail = dPct !== null
          ? { planLabel: '每日上限', planValue: '已使用 ' + dPct + '%', planSubtext: null, planUsedPercent: dPct, extraLabel: mPct !== null ? '每月上限' : null, extraValue: mPct !== null ? ('已使用 ' + mPct + '%') : null, extraSubtext: null, extraUsedPercent: mPct }
          : { planLabel: '每月上限', planValue: '已使用 ' + mPct + '%', planSubtext: null, planUsedPercent: mPct, extraLabel: null, extraValue: null, extraSubtext: null, extraUsedPercent: null };
      }
    }
    let quotaText = (detail && (detail.planValue || detail.planLabel)) || (window.__maamQuota && window.__maamQuota.text) || '';
    let quotaPct = detail && typeof detail.planUsedPercent === 'number' ? Math.max(0, 100 - detail.planUsedPercent) : (window.__maamQuota ? window.__maamQuota.pct : null);
    const cands = [];
    if (window.__maamApiEmail) cands.push(window.__maamApiEmail);
    document.querySelectorAll('[data-email],[aria-label*="@"],[title*="@"],a[href^="mailto:"]').forEach((el) => {
      const raw = (el.getAttribute('data-email') || el.getAttribute('aria-label') || el.getAttribute('title') || el.getAttribute('href') || '').replace(/^mailto:/i, '');
      appendRawEmails(raw, cands);
    });
    if (!hasComposer) appendRawEmails(bodyText, cands);
    const clean = cands.map((x) => String(x).toLowerCase()).filter((x) => !bad.test(x) && !x.endsWith('@example.com'));
    const foundEmail = clean.find((e) => !providerMail.test(e)) || clean[0] || '';
    const displayName = (window.__maamApiName || window.__maamNextFName || '').trim();
    const isMuseHost = host === 'muse.ai' || host.endsWith('.muse.ai');
    const badAgentRe = /^(?:Meta|Muse|Hark|Button|Settings|Profile|Account|User|Avatar|Loading|Unknown|Hatch|Home|Chat|New Chat|Log in|Sign up|待登录账号|已登录账号|通用|设置|空闲中?|待命|在线|已连接|工作中|思考中|已休眠|休眠中?|忙碌|预热中|聊天|通话|邀请|批准记录)$/i;
    const taskPhraseRe = /(?:预定任务|智能体功能导览|查看所有|任务导览|^每天|^每周|^每月|^定时|^提醒|^任务\s*\d|^(?:正在|努力|仍在|即将|准备|开始|重新)|^(?:预热|连接|重连|启动|初始化|唤醒|加载|思考|工作|搜索|检索|回复|输入|生成|处理|准备|发送|待命|空闲|休眠|同步|刷新|等待|执行|运行|分析|读取|解析|查询)中$)/i;
    const validAgent = (raw) => {
      const s = unescapeUnicode(raw || '').replace(/\s+/g, ' ').trim();
      if (!s || s.length > 40 || s.includes('@') || /^https?:\/\//i.test(s) || /^\d+$/.test(s) || badAgentRe.test(s) || taskPhraseRe.test(s)) return '';
      if (/^(?:[(（]\d+\+?[)）]\s*)?(?:聊天|chats?)(?:\s*[(（]\d+\+?[)）])?$/i.test(s) || /[，。！？：；、,.!?:;\n\r]/.test(s)) return '';
      return s;
    };
    const agentName = isMuseHost && typeof window.__maamReadAgentName === 'function'
      ? window.__maamReadAgentName(host, hasComposer, composerCenterX, { apiName: unescapeUnicode(window.__maamAgentName || '') })
      : validAgent(window.__maamAgentName || '');
    return JSON.stringify({ auth: true, loggedOut: false, staleSession: false, typed, email: foundEmail, displayName, agentName, avatar: extractAvatar(), quotaText, quotaPct, quotaDetail: detail });
  } catch (_) {
    return JSON.stringify({ auth: false, loggedOut: false, staleSession: false, typed: '', email: '', displayName: '', agentName: '', avatar: '', quotaText: '', quotaPct: null, quotaDetail: null });
  }
})();
"""#
}
