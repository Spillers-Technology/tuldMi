import AVFoundation
import BackgroundTasks
import CallKit
import CryptoKit
import LocalAuthentication
import UIKit
import VisionKit
import WebKit

@main
final class PhoneApp: UIResponder, UIApplicationDelegate {
    fileprivate static let upgradeTask = "us.spillerstech.tuldmi.transcript-upgrades"
    var window: UIWindow?

    func application(
        _ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
    ) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        let controller = VisitController()
        window.rootViewController = controller
        BGTaskScheduler.shared.register(forTaskWithIdentifier: Self.upgradeTask, using: .main) { [weak controller] task in
            guard let controller, let processing = task as? BGProcessingTask else {
                task.setTaskCompleted(success: false)
                return
            }
            controller.runBackgroundUpgrade(processing)
        }
        window.makeKeyAndVisible()
        self.window = window
        return true
    }
}

private enum WebPage {
    static let url = Bundle.main.url(forResource: "index", withExtension: "html", subdirectory: "Web")

    static func matches(_ candidate: URL?) -> Bool {
        guard let url, let candidate, candidate.isFileURL else { return false }
        return candidate.resolvingSymlinksInPath() == url.resolvingSymlinksInPath()
    }
}

private final class BridgeHandler: NSObject, WKScriptMessageHandler {
    weak var controller: VisitController?

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame,
              WebPage.matches(message.frameInfo.request.url),
              let body = message.body as? [String: String], let action = body["name"]
        else { return }
        controller?.action(action, argument: body["arg"] ?? "")
    }
}

private final class NativeOutput {
    var text = ""
    var pcm: [Float] = []

    var context: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }

    static let writeText: TuldMiBytes = { context, bytes, count in
        guard let context, let bytes else { return }
        Unmanaged<NativeOutput>.fromOpaque(context).takeUnretainedValue().text =
            String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
    }

    static let writePCM: TuldMiSamples = { context, samples, count in
        guard let context, let samples else { return }
        Unmanaged<NativeOutput>.fromOpaque(context).takeUnretainedValue().pcm =
            Array(UnsafeBufferPointer(start: samples, count: count))
    }
}

final class VisitController: UIViewController, WKNavigationDelegate, DataScannerViewControllerDelegate, CXCallObserverDelegate {
    private let cover = UIView()
    private let coverLabel = UILabel()
    private let retryButton = UIButton(type: .system)
    private var web: WKWebView!
    private var pageLoaded = false
    private var lockedScreenReady = false
    private var loadTimeout: DispatchWorkItem?
    private var unlocked = false
    private var auth: LAContext?
    private var pendingUnlock = false
    private var lastMessage: String?
    private var errorMessage: String?
    private var interruptionNotice: String?
    private var awaitingInterruptionEnd = false
    private var resumeRecommended = false
    private let calls = CXCallObserver()
    private var interruptedByCall = false
    private var callResumeRetries = 0
    private var hasActiveCall: Bool { calls.calls.contains { !$0.hasEnded } }
    private var awaitingInputReturn = false
    private var autoResume: Bool { (UserDefaults.standard.object(forKey: "autoResumeVisit") as? Bool) ?? true }
    private var audioSaveTask = UIBackgroundTaskIdentifier.invalid
    private var vault: VisitVault?
    private var visits: [PhoneVisit] = []
    private var capture: SpeechCapture?
    private var startingCapture: Task<Void, Never>?
    private var captureAttempt: UUID?
    private var stopDuringStart: Bool?
    private var captureOffset: Int64 = 0
    private let dualMicProbe = DualMicProbe()
    private var microphoneOptions: [AVAudioSessionPortDescription] = []
    private var selectedInput: String? { UserDefaults.standard.string(forKey: "visitMicrophone") }
    private var activeId: Int64?
    private var origin: ContinuousClock.Instant?
    private var state = "idle"
    private var timer: Timer?
    private var nextId: Int64 = 0
    private var playingId: Int64?
    private var playingVisitId: Int64?
    private var playbackQueue: ArraySlice<Int64> = []
    private var playback: (AVAudioEngine, AVAudioPlayerNode)?
    private let worker = DispatchQueue(label: "tuldmi.speech", qos: .utility)
    private var processing = false
    private var downloading: PhoneModel?
    private var upgradeRunning: UUID?
    private var backgroundUpgrade: BGProcessingTask?
    private var recoveredMs: Int64 = 0
    private var upgradesPaused: Bool { UserDefaults.standard.bool(forKey: "upgradesPaused") }
    private var onPower: Bool { [.charging, .full].contains(UIDevice.current.batteryState) }
    private var pendingStart = false
    private var pendingInputLabels: [String]?
    private var pendingScan: Int64?
    private var scanning: (DataScannerViewController, Int64)?
    private var sending = false
    private var settingsDays: Int { (UserDefaults.standard.object(forKey: "retentionDays") as? Int) ?? 7 }
    private var allowed: Bool { unlocked && UIApplication.shared.applicationState == .active }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let handler = BridgeHandler()
        handler.controller = self
        configuration.userContentController.add(handler, name: "visitAction")
        let script = """
        (() => {
          let current = '{"locked":true,"message":null}';
          let micTest = 'null';
          window.TuldMi = {
            snapshot: () => current,
            micTestSnapshot: () => micTest,
            action: (name, arg) => window.webkit.messageHandlers.visitAction.postMessage({name, arg}),
            lockedScreenReady: () => window.webkit.messageHandlers.visitAction.postMessage({name: 'ready'}),
            setSnapshot: value => { current = JSON.stringify(value); micTest = JSON.stringify(value.micTest ?? null); },
            setMicTest: value => { micTest = JSON.stringify(value); },
          };
        })();
        """
        configuration.userContentController.addUserScript(
            WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true)
        )
        web = WKWebView(frame: .zero, configuration: configuration)
        web.navigationDelegate = self
        web.scrollView.contentInsetAdjustmentBehavior = .never
        web.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(web)
        cover.backgroundColor = .systemBackground
        cover.translatesAutoresizingMaskIntoConstraints = false
        coverLabel.font = .preferredFont(forTextStyle: .body)
        coverLabel.textAlignment = .center
        coverLabel.numberOfLines = 0
        retryButton.setTitle("Try again", for: .normal)
        retryButton.addTarget(self, action: #selector(loadPage), for: .touchUpInside)
        let status = UIStackView(arrangedSubviews: [coverLabel, retryButton])
        status.axis = .vertical
        status.spacing = 12
        status.translatesAutoresizingMaskIntoConstraints = false
        cover.addSubview(status)
        view.addSubview(cover)
        NSLayoutConstraint.activate([
            web.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            web.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
            web.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
            cover.topAnchor.constraint(equalTo: view.topAnchor), cover.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            cover.leadingAnchor.constraint(equalTo: view.leadingAnchor), cover.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            status.centerXAnchor.constraint(equalTo: cover.centerXAnchor),
            status.centerYAnchor.constraint(equalTo: cover.centerYAnchor),
            status.leadingAnchor.constraint(greaterThanOrEqualTo: cover.leadingAnchor, constant: 24),
            status.trailingAnchor.constraint(lessThanOrEqualTo: cover.trailingAnchor, constant: -24),
        ])
        loadPage()

        let notifications = NotificationCenter.default
        calls.setDelegate(self, queue: .main)
        UIDevice.current.isBatteryMonitoringEnabled = true
        notifications.addObserver(self, selector: #selector(powerChanged), name: UIDevice.batteryStateDidChangeNotification, object: nil)
        notifications.addObserver(self, selector: #selector(mask), name: UIApplication.willResignActiveNotification, object: nil)
        notifications.addObserver(self, selector: #selector(background), name: UIApplication.didEnterBackgroundNotification, object: nil)
        notifications.addObserver(self, selector: #selector(foreground), name: UIApplication.didBecomeActiveNotification, object: nil)
        notifications.addObserver(self, selector: #selector(interrupted(_:)), name: AVAudioSession.interruptionNotification, object: nil)
        notifications.addObserver(self, selector: #selector(audioChanged(_:)), name: .AVAudioEngineConfigurationChange, object: nil)
        notifications.addObserver(self, selector: #selector(inputChanged(_:)), name: AVAudioSession.routeChangeNotification, object: nil)
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            guard let self else { return }
            if self.state == "recording" && self.elapsed - self.recoveredMs >= 3_600_000 { self.finish(interrupted: false) }
            self.publish()
        }
    }

    deinit {
        timer?.invalidate()
        loadTimeout?.cancel()
        NotificationCenter.default.removeObserver(self)
        if let speechModel { tuldmi_speech_close(speechModel) }
    }

    @objc private func loadPage() {
        lock()
        pageLoaded = false
        coverLabel.text = "Opening tuldMi…"
        retryButton.isHidden = true
        loadTimeout?.cancel()
        guard let url = WebPage.url else {
            showPageError()
            return
        }
        let timeout = DispatchWorkItem { [weak self] in
            guard let self, !self.lockedScreenReady else { return }
            self.showPageError()
        }
        loadTimeout = timeout
        DispatchQueue.main.asyncAfter(deadline: .now() + 10, execute: timeout)
        web.loadFileURL(url, allowingReadAccessTo: url)
    }

    private func showPageError() {
        diagnosePage("visit screen unavailable")
        coverLabel.text = "tuldMi couldn’t open the visit screen."
        retryButton.isHidden = false
        cover.isHidden = false
    }

    private func revealPage() {
        let reveal = pageLoaded && (unlocked || lockedScreenReady)
            && UIApplication.shared.applicationState == .active
        if reveal && !cover.isHidden { diagnosePage("visit screen ready") }
        cover.isHidden = reveal
    }

    private func diagnosePage(_ message: String) {
        guard ProcessInfo.processInfo.environment["TULDMI_VERIFY_UI"] == "1" else { return }
        FileHandle.standardOutput.write(Data("tuldMi: \(message)\n".utf8))
    }

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let okay = WebPage.matches(navigationAction.request.url) && navigationAction.targetFrame?.isMainFrame == true
        if !okay { diagnosePage("navigation declined") }
        decisionHandler(okay ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        pageLoaded = true
        diagnosePage("local page loaded")
        publish()
        revealPage()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if (error as NSError).code != NSURLErrorCancelled { showPageError() }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        if (error as NSError).code != NSURLErrorCancelled { showPageError() }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        lock()
        pageLoaded = false
        showPageError()
    }

    @objc private func mask() {
        cover.isHidden = false
        stopPlayback()
    }

    @objc private func background() {
        pendingStart = false
        pendingScan = nil
        if let scanner = scanning?.0 {
            scanner.stopScanning()
            scanner.navigationController?.dismiss(animated: false)
            scanning = nil
        }
        lock()
        scheduleUpgrades()
    }

    @objc private func foreground() {
        finishUnlockIfActive()
        callEndedIfReady()
        if pendingStart && allowed {
            pendingStart = false
            start()
        }
        if let pendingScan, allowed {
            self.pendingScan = nil
            openScanner(pendingScan)
        }
        revealPage()
        kick()
        publish()
    }

    @objc private func interrupted(_ notification: Notification) {
        guard let raw = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
              let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
        switch type {
        case .began:
            if dualMicProbe.busy { dualMicProbe.clear(); publishMicTest() }
            guard state == "recording" || state == "starting" ||
                  (state == "stopping" || state == "paused") && interruptionNotice != nil else { return }
            if hasActiveCall { interruptedByCall = autoResume }
            awaitingInterruptionEnd = autoResume
            resumeRecommended = false
            if state == "starting" { startingCapture?.cancel() }
            else { pause(afterInterruption: true) }
        case .ended:
            guard awaitingInterruptionEnd else { return }
            awaitingInterruptionEnd = false
            let options = notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            resumeRecommended = AVAudioSession.InterruptionOptions(rawValue: options).contains(.shouldResume)
            resumeAutomaticallyIfReady()
        @unknown default: break
        }
    }

    func callObserver(_ callObserver: CXCallObserver, callChanged call: CXCall) {
        if !call.hasEnded {
            if dualMicProbe.busy { dualMicProbe.clear(); publishMicTest() }
            guard state == "recording" || state == "starting" ||
                  state == "stopping" && interruptionNotice != nil ||
                  state == "paused" && awaitingInterruptionEnd else { return }
            interruptedByCall = autoResume
            awaitingInterruptionEnd = autoResume
            resumeRecommended = false
            if state == "starting" { startingCapture?.cancel() }
            else { pause(afterInterruption: true) }
        } else {
            callEndedIfReady()
        }
    }

    private func callEndedIfReady() {
        guard interruptedByCall, autoResume, !hasActiveCall else { return }
        interruptedByCall = false
        awaitingInterruptionEnd = false
        callResumeRetries = 2
        resumeRecommended = true
        resumeAutomaticallyIfReady()
    }

    private func resumeAutomaticallyIfReady() {
        guard state == "paused", autoResume, resumeRecommended, !hasActiveCall else { return }
        resumeRecommended = false
        do { try resume() }
        catch { interruptionNotice = "The microphone is still unavailable. Tap Resume when you’re ready." }
        publish()
    }

    private func setAutoResume(_ enabled: Bool) {
        UserDefaults.standard.set(enabled, forKey: "autoResumeVisit")
        if !enabled {
            awaitingInterruptionEnd = false
            resumeRecommended = false
            awaitingInputReturn = false
            interruptedByCall = false
            callResumeRetries = 0
        }
    }

    @objc private func audioChanged(_ notification: Notification) {
        guard let engine = notification.object as? AVAudioEngine else { return }
        DispatchQueue.main.async { [weak self, weak engine] in
            if let self, let engine, self.capture?.ownsEngine(engine) == true {
                self.handleInputChange()
                if self.state == "recording" && !engine.isRunning { self.pause(afterInterruption: true) }
            }
        }
    }

    @objc private func inputChanged(_ notification: Notification) {
        let added = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            == AVAudioSession.RouteChangeReason.newDeviceAvailable.rawValue
        DispatchQueue.main.async { [weak self] in self?.handleInputChange(deviceAdded: added) }
    }

    private func handleInputChange(deviceAdded: Bool = false) {
        if dualMicProbe.busy { dualMicProbe.routeChanged(); publishMicTest(); return }
        let audio = AVAudioSession.sharedInstance()
        if let available = audio.availableInputs { microphoneOptions = available }
        if state == "recording", capture?.isOnSelectedRoute() == false {
            awaitingInputReturn = autoResume
            pause(afterInterruption: true)
            interruptionNotice = "The selected microphone disconnected. Reconnect it or choose another microphone."
        } else if let selectedInput, deviceAdded, state == "paused", awaitingInputReturn, !awaitingInterruptionEnd,
                  selectedInput == "both" || microphoneOptions.contains(where: { $0.uid == selectedInput || "stereo:" + $0.uid == selectedInput }) {
            awaitingInputReturn = false
            resumeRecommended = true
            resumeAutomaticallyIfReady()
        }
        publish()
    }

    private func listMicrophones() {
        guard !dualMicProbe.busy, state == "idle" || state == "paused" else { return }
        stopPlayback()
        do { microphoneOptions = try SpeechCapture.listInputs() }
        catch { lastMessage = "Microphones are unavailable right now. Try refreshing after the other audio session ends." }
    }

    private func selectMicrophone(_ id: String) {
        guard state == "idle" || state == "paused" else { return }
        if id == "system" { UserDefaults.standard.removeObject(forKey: "visitMicrophone") }
        else if id == "both" || microphoneOptions.contains(where: { $0.uid == id || "stereo:" + $0.uid == id }) {
            UserDefaults.standard.set(id, forKey: "visitMicrophone")
        }
        awaitingInputReturn = false
        if let vault, let index = visits.firstIndex(where: { $0.id == activeId }), visits[index].pinnedInputs != nil {
            var visit = visits[index]
            visit.pinnedInputs = nil
            do { try vault.save(visit); visits[index] = visit }
            catch { lastMessage = "Couldn’t update the microphone selection. Check storage." }
        }
    }

    @objc private func powerChanged() {
        kick()
        publish()
    }

    private func lock() {
        cover.isHidden = false
        dualMicProbe.clear()
        unlocked = false
        pendingUnlock = false
        let cancelledAuth = auth
        auth = nil
        cancelledAuth?.invalidate()
        lockedScreenReady = false
        pendingScan = nil
        lastMessage = nil
        stopPlayback()
        publish()
    }

    private func unlock() {
        guard UIApplication.shared.applicationState == .active,
              !unlocked, auth == nil, !pendingUnlock else { return }
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            lastMessage = (error as? LAError)?.code == .passcodeNotSet
                ? "Set a passcode in Settings to unlock visits."
                : "iPhone authentication is unavailable. Try unlocking again."
            diagnosePage("authentication unavailable (\(error?.code ?? 0))")
            publish()
            return
        }
        auth = context
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "Unlock saved visits") { [weak self] success, error in
            DispatchQueue.main.async {
                guard let self, self.auth === context else { return }
                self.auth = nil
                if success {
                    self.pendingUnlock = true
                    self.diagnosePage("authentication succeeded")
                    self.finishUnlockIfActive()
                } else {
                    let code = (error as? LAError)?.code
                    self.diagnosePage("authentication declined (\(code?.rawValue ?? 0))")
                    switch code {
                    case .passcodeNotSet:
                        self.lastMessage = "Set a passcode in Settings to unlock visits."
                    case .userCancel, .systemCancel, .appCancel:
                        self.lastMessage = "Authentication was cancelled. Tap Unlock visits to try again."
                    default:
                        self.lastMessage = "iPhone authentication couldn’t finish. Try Face ID or your passcode again."
                    }
                    self.publish()
                }
            }
        }
    }

    private func finishUnlockIfActive() {
        guard pendingUnlock, UIApplication.shared.applicationState == .active else { return }
        pendingUnlock = false
        do {
            try loadLibrary()
            unlocked = true
            lastMessage = nil
            diagnosePage("visit library unlocked")
            expire()
            kick()
        } catch {
            lastMessage = "Can’t open encrypted visits. Check storage and try unlocking again."
        }
        publish()
        revealPage()
    }

    private func loadLibrary() throws {
        guard vault == nil else { return }
        let vault = try VisitVault()
        visits = try vault.load().sorted { $0.id < $1.id }
        for index in visits.indices where (visits[index].upgrade?.attempts ?? 0) >= 2 {
            visits[index].upgrade?.failed = true
            try vault.save(visits[index])
        }
        self.vault = vault
        nextId = visits.flatMap { [$0.id] + $0.segments.map(\.id) }.max() ?? 0
        if let visit = visits.last(where: { $0.endedAt == nil }) {
            activeId = visit.id
            recoveredMs = max(visit.savedThrough, Int64(Date.now.timeIntervalSince1970 * 1_000)) - visit.startedAt
            origin = ContinuousClock.now
            state = "paused"
            interruptionNotice = "Visit recovered. Resume recording when you’re ready."
        }
    }

    private func publish() {
        guard pageLoaded else { return }
        var value: [String: Any] = ["locked": !allowed, "message": lastMessage as Any? ?? NSNull()]
        if allowed {
            let rows = visits.map { visit -> [String: Any] in
                let clips = visit.segments.map { segment -> [String: Any] in
                    let running = processingClip == segment.id
                    return [
                        "id": segment.id, "offsetMs": segment.offsetMs, "durationMs": segment.durationMs,
                        "status": running ? "processing" : segment.status, "text": segment.text as Any? ?? NSNull(),
                    ]
                }
                return [
                    "id": visit.id, "startedAt": visit.startedAt, "endedAt": visit.endedAt as Any? ?? NSNull(),
                    "interrupted": visit.interrupted, "segments": clips, "mixed": visit.mixed == true,
                    "transcriptModel": visit.transcriptModel?.rawValue as Any? ?? NSNull(),
                ]
            }
            let micOptions: [[String: Any]] = microphoneOptions.map { port in
                ["id": port.uid, "name": port.portName, "receiver": DualMicProbe.isReceiver(port), "channels": port.channels?.count ?? 0]
            }
            let activeMic = state == "recording" ? AVAudioSession.sharedInstance().currentRoute.inputs.first?.portName : nil
            let inputLabels = visits.first(where: { $0.id == activeId })?.inputLabels ?? []
            let inputNames = capture?.hasDuplicateFeed() == true ? ["Receiver · mixed feed"] : capture?.inputNames ?? []
            let levels = capture?.levels() ?? []
            let live: [[String: Any]] = inputNames.enumerated().map { index, name in
                let label = inputLabels.indices.contains(index) ? inputLabels[index] : ""
                return ["name": name, "label": label, "level": levels.indices.contains(index) ? levels[index] : 0]
            }
            var microphones: [String: Any] = ["selected": selectedInput ?? "system", "options": micOptions,
                                              "active": activeMic as Any? ?? NSNull(), "live": live]
            if #available(iOS 26.2, *) { microphones["both"] = true }
            let jobs: [[String: Any]] = visits.compactMap { visit in
                visit.upgrade.map { $0.snapshot(visit, running: upgradeRunning == $0.id) }
            }
            let upgrades: [String: Any] = ["paused": upgradesPaused, "charging": onPower, "jobs": jobs]
            value["platform"] = "ios"
            value["phoneTransfer"] = true
            value["sendingVisit"] = sending
            value["model"] = modelStatus(.tiny)
            value["upgradeModels"] = ["small": modelStatus(.small), "large": modelStatus(.large)]
            value["upgrades"] = upgrades
            value["mic"] = AVAudioApplication.shared.recordPermission == .granted
            value["notifications"] = true
            value["state"] = state
            value["elapsedMs"] = elapsed
            value["autoResume"] = autoResume
            value["micTest"] = dualMicProbe.snapshot()
            value["microphones"] = microphones
            value["error"] = (errorMessage ?? interruptionNotice) as Any? ?? NSNull()
            value["retentionDays"] = settingsDays
            value["playingId"] = playingId as Any? ?? NSNull()
            value["playingVisitId"] = playingVisitId as Any? ?? NSNull()
            value["visits"] = rows
        }
        guard let bytes = try? JSONSerialization.data(withJSONObject: value),
              let json = String(data: bytes, encoding: .utf8) else { return }
        web.evaluateJavaScript("void window.TuldMi?.setSnapshot(\(json))", completionHandler: nil)
    }

    private func publishMicTest() {
        guard pageLoaded, let bytes = try? JSONSerialization.data(withJSONObject: dualMicProbe.snapshot()),
              let json = String(data: bytes, encoding: .utf8) else { return }
        web.evaluateJavaScript("void window.TuldMi?.setMicTest(\(allowed ? json : "null"))", completionHandler: nil)
    }

    private func startMicTest(receiver: Bool, receiverId: String) {
        guard state == "idle", !dualMicProbe.busy else { return }
        guard AVAudioApplication.shared.recordPermission == .granted else {
            AVAudioApplication.requestRecordPermission { [weak self] granted in
                DispatchQueue.main.async {
                    self?.lastMessage = granted ? "Tap Start test again when you’re ready." : "Allow microphone access in Settings."
                    self?.publish()
                }
            }
            return
        }
        stopPlayback()
        dualMicProbe.start(receiver: receiver, selected: receiver ? receiverId : selectedInput) { [weak self] in self?.publishMicTest() }
    }

    func action(_ name: String, argument: String) {
        let id = Int64(argument)
        if name == "ready" {
            if !unlocked {
                lockedScreenReady = true
                loadTimeout?.cancel()
                revealPage()
            }
            return
        }
        if name == "unlock" { unlock(); return }
        guard allowed else { return }
        lastMessage = nil
        do {
            switch name {
            case "lock": lock()
            case "start", "startManual":
                if state == "idle" {
                    setAutoResume(name == "start")
                    pendingInputLabels = (try? JSONDecoder().decode([String].self, from: Data(argument.utf8)))?
                        .prefix(2).map { String($0.trimmingCharacters(in: .whitespacesAndNewlines).prefix(48)) }
                    requestStart()
                }
            case "enableAutoResume", "disableAutoResume": setAutoResume(name == "enableAutoResume")
            case "listMics": listMicrophones()
            case "selectMic": selectMicrophone(argument)
            case "startMicTest", "startReceiverTest": startMicTest(receiver: name == "startReceiverTest", receiverId: argument)
            case "stopMicTest": dualMicProbe.stop()
            case "clearMicTest": dualMicProbe.clear()
            case "replayPhoneMic", "replayHeadsetMic":
                if state == "idle" { dualMicProbe.replay(name == "replayPhoneMic" ? 0 : 1) }
            case "pause": pause()
            case "resume": try resume()
            case "stop": finish(interrupted: false)
            case "download": download(.tiny)
            case "downloadSmall": download(.small)
            case "downloadLarge": download(.large)
            case "upgradeSmall", "chargeSmall": if let id { try queueUpgrade(id, model: .small, chargingOnly: name == "chargeSmall") }
            case "upgradeLarge", "chargeLarge": if let id { try queueUpgrade(id, model: .large, chargingOnly: name == "chargeLarge") }
            case "pauseUpgrades", "playUpgrades":
                UserDefaults.standard.set(name == "pauseUpgrades", forKey: "upgradesPaused")
                scheduleUpgrades()
                kick()
            case "retryUpgrade", "cancelUpgrade": if let id { try editUpgrade(id, retry: name == "retryUpgrade") }
            case "retry": try retry()
            case "delete": if let id { try delete(id) }
            case "retention":
                if let id, [0, 1, 7, 30].contains(id) {
                    UserDefaults.standard.set(Int(id), forKey: "retentionDays")
                    expire()
                }
            case "replay": if let id { stopPlayback(); try replay(id) }
            case "replayVisit": if let id { try replayVisit(id) }
            case "stopPlayback": stopPlayback()
            case "copy", "copyPlain": if let id { copy(id, plain: name == "copyPlain") }
            case "shareTranscript": if let id { shareTranscript(id) }
            case "sendDesktop": if let id { scan(id) }
            default: break
            }
        } catch {
            lastMessage = name == "resume" && interruptionNotice != nil
                ? "The microphone is still unavailable. Try resuming when the call or other audio session ends."
                : "This action couldn’t finish. Check microphone access and available storage."
        }
        publish()
    }

    private var elapsed: Int64 {
        guard let origin else { return 0 }
        let parts = origin.duration(to: ContinuousClock.now).components
        return recoveredMs + parts.seconds * 1_000 + parts.attoseconds / 1_000_000_000_000_000
    }

    private func requestStart() {
        guard state == "idle", !dualMicProbe.busy else { return }
        dualMicProbe.clear()
        AVAudioApplication.requestRecordPermission { [weak self] granted in
            DispatchQueue.main.async {
                guard let self, self.unlocked else { return }
                if granted {
                    if self.allowed { self.start() }
                    else { self.pendingStart = true }
                } else { self.lastMessage = "Allow microphone access in Settings." }
                self.publish()
            }
        }
    }

    private func allocateId() -> Int64 { nextId += 1; return nextId }

    private func start() {
        guard state == "idle", let vault else { return }
        stopPlayback()
        errorMessage = nil
        interruptionNotice = nil
        var visit = PhoneVisit(
            id: allocateId(), transferId: UUID(), startedAt: Int64(Date.now.timeIntervalSince1970 * 1_000)
        )
        visit.inputLabels = pendingInputLabels
        pendingInputLabels = nil
        do {
            try vault.save(visit)
            visits.append(visit)
            activeId = visit.id
            origin = ContinuousClock.now
            recoveredMs = 0
            state = "paused"
            try resume()
        } catch {
            finish(interrupted: true)
            lastMessage = "Couldn’t start recording. Check microphone access and available storage."
        }
    }

    private func resume() throws {
        guard state == "paused", let id = activeId,
              !hasActiveCall,
              let vad = Bundle.main.url(forResource: "ggml-silero-v6.2.0", withExtension: "bin")
        else { throw VisitFailure.unavailable }
        let input = selectedInput
        let attempt = UUID()
        captureAttempt = attempt
        let candidate = try SpeechCapture(vad: vad, choice: input ?? "system") { [weak self] clips in
            DispatchQueue.main.async {
                guard let self else { return }
                self.record(clips, visitId: id, base: self.captureOffset)
            }
        } onFailure: { [weak self] in
            DispatchQueue.main.async {
                guard let self, self.captureAttempt == attempt, self.state == "recording" else { return }
                let duplicate = self.capture?.hasDuplicateFeed() == true
                self.pause(afterInterruption: true)
                if duplicate { self.interruptionNotice = "Both microphones delivered the same feed. Reconnect the headset or choose one microphone." }
            }
        }
        state = "starting"
        startingCapture = Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                let pins = self.visits.first(where: { $0.id == id })?.pinnedInputs ?? []
                try await candidate.start(pinned: pins) { ports in
                    guard let vault = self.vault, let index = self.visits.firstIndex(where: { $0.id == id }) else {
                        throw VisitFailure.unavailable
                    }
                    if self.visits[index].pinnedInputs != ports {
                        var visit = self.visits[index]
                        visit.pinnedInputs = ports
                        try vault.save(visit)
                        self.visits[index] = visit
                    }
                }
                self.captureOffset = self.elapsed
                self.capture = candidate
                self.state = "recording"
                self.interruptionNotice = nil
                self.awaitingInterruptionEnd = false
                self.resumeRecommended = false
                self.awaitingInputReturn = false
                self.callResumeRetries = 0
            } catch {
                self.state = "paused"
                self.interruptionNotice = (error as? RouteError)?.message ?? (input == nil
                    ? "The microphone is unavailable. Tap Resume when you’re ready."
                    : "The selected microphone is unavailable. Reconnect it or choose another microphone.")
                if !Task.isCancelled && self.callResumeRetries > 0 {
                    self.callResumeRetries -= 1
                    DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(600)) { [weak self] in
                        guard let self, self.activeId == id, self.state == "paused", self.autoResume,
                              !self.hasActiveCall, !self.awaitingInterruptionEnd else { return }
                        self.resumeRecommended = true
                        self.resumeAutomaticallyIfReady()
                    }
                }
            }
            self.startingCapture = nil
            if let stop = self.stopDuringStart {
                self.stopDuringStart = nil
                self.finish(interrupted: stop)
            } else if Task.isCancelled {
                self.resumeAutomaticallyIfReady()
            }
            self.publish()
        }
    }

    private func record(_ clips: [PhoneCaptureClip], visitId: Int64, base: Int64) {
        guard let vault, let index = visits.firstIndex(where: { $0.id == visitId && $0.endedAt == nil }) else { return }
        do {
            for audio in clips {
                var clip = PhoneSegment(id: allocateId(), offsetMs: base + audio.offset, durationMs: audio.duration)
                if !audio.stems.isEmpty { clip.hasStems = true }
                visits[index] = try vault.append(clip, audio: audio, visit: visits[index])
            }
            kick()
        } catch {
            errorMessage = "Storage couldn’t save the latest audio."
            finish(interrupted: true)
        }
    }

    private func keepAliveForAudioSave() {
        guard audioSaveTask == .invalid else { return }
        audioSaveTask = UIApplication.shared.beginBackgroundTask(withName: "Save tuldMi speech") { [weak self] in
            self?.endAudioSave()
        }
    }

    private func endAudioSave() {
        guard audioSaveTask != .invalid else { return }
        let task = audioSaveTask
        audioSaveTask = .invalid
        UIApplication.shared.endBackgroundTask(task)
    }

    private func pause(afterInterruption: Bool = false) {
        guard state == "recording", let capture else { return }
        if afterInterruption {
            interruptionNotice = "The microphone was interrupted. Resume this visit when you’re ready."
        }
        state = "stopping"
        keepAliveForAudioSave()
        capture.stop { [weak self] in
            guard let self else { return }
            self.capture = nil
            self.state = "paused"
            self.publish()
            self.endAudioSave()
            self.resumeAutomaticallyIfReady()
        }
    }

    private func finish(interrupted: Bool) {
        if let startingCapture {
            stopDuringStart = interrupted
            state = "stopping"
            startingCapture.cancel()
            return
        }
        guard state == "recording" || state == "paused", let id = activeId else { return }
        let endOffset = elapsed
        state = "stopping"
        let complete = { [weak self] in
            guard let self else { return }
            if let index = self.visits.firstIndex(where: { $0.id == id }) {
                self.visits[index].endedAt = max(self.visits[index].savedThrough, self.visits[index].startedAt + endOffset)
                self.visits[index].interrupted = interrupted
                do { try self.vault?.save(self.visits[index]) }
                catch { self.errorMessage = "The final visit state couldn’t be saved." }
            }
            self.capture = nil
            self.activeId = nil
            self.origin = nil
            self.recoveredMs = 0
            self.state = "idle"
            self.interruptionNotice = nil
            self.awaitingInterruptionEnd = false
            self.resumeRecommended = false
            self.awaitingInputReturn = false
            self.interruptedByCall = false
            self.callResumeRetries = 0
            self.captureAttempt = nil
            self.kick()
            self.publish()
            self.endAudioSave()
        }
        if let capture {
            keepAliveForAudioSave()
            capture.stop(after: complete)
        } else {
            complete()
        }
    }

    private func expire() {
        guard let vault, settingsDays != 0 else { return }
        let cutoff = Int64(Date.now.timeIntervalSince1970 * 1_000) - Int64(settingsDays) * 86_400_000
        visits.removeAll { visit in
            guard let end = visit.endedAt, end < cutoff, visit.upgrade == nil, visit.segments.allSatisfy({ $0.status == "done" })
            else { return false }
            do { try vault.remove(visit); return true }
            catch { return false }
        }
    }

    private func delete(_ id: Int64) throws {
        guard let vault, let index = visits.firstIndex(where: { $0.id == id && $0.endedAt != nil })
        else { throw VisitFailure.invalid }
        stopPlayback()
        try vault.remove(visits[index])
        visits.remove(at: index)
        scheduleUpgrades()
    }

    private func retry() throws {
        guard let vault else { return }
        for index in visits.indices where visits[index].segments.contains(where: { $0.status == "failed" }) {
            var visit = visits[index]
            for clip in visit.segments.indices where visit.segments[clip].status == "failed" {
                visit.segments[clip].status = "queued"
            }
            try vault.save(visit)
            visits[index] = visit
        }
        kick()
    }

    private var processingClip: Int64?
    private var speechModel: OpaquePointer?
    private var loadedModel: URL?

    private func modelStatus(_ model: PhoneModel) -> String {
        if downloading == model { return "downloading" }
        guard let vault, FileManager.default.fileExists(atPath: vault.model(model).path) else { return "missing" }
        return "ready"
    }

    private func queueUpgrade(_ id: Int64, model: PhoneModel, chargingOnly: Bool) throws {
        guard let vault, modelStatus(model) == "ready",
              let index = visits.firstIndex(where: { $0.id == id && $0.endedAt != nil && $0.upgrade == nil }),
              !visits[index].segments.isEmpty, visits[index].segments.allSatisfy({ $0.status == "done" }),
              model.upgrades(visits[index].transcriptModel) else { throw VisitFailure.invalid }
        var visit = visits[index]
        visit.upgrade = TranscriptUpgrade(model: model, chargingOnly: chargingOnly)
        try vault.save(visit)
        visits[index] = visit
        scheduleUpgrades()
        kick()
    }

    private func editUpgrade(_ id: Int64, retry: Bool) throws {
        guard let vault, let index = visits.firstIndex(where: { $0.id == id && $0.upgrade != nil }) else { return }
        var visit = visits[index]
        if retry {
            visit.upgrade?.failed = false
            visit.upgrade?.attempts = nil
        } else {
            visit.upgrade = nil
        }
        try vault.save(visit)
        visits[index] = visit
        scheduleUpgrades()
        kick()
    }

    private func scheduleUpgrades(retry: Bool = false) {
        guard vault != nil || retry else { return }
        if !upgradesPaused && (retry || visits.contains(where: { $0.upgrade?.failed == false })) {
            let request = BGProcessingTaskRequest(identifier: PhoneApp.upgradeTask)
            request.requiresExternalPower = true
            try? BGTaskScheduler.shared.submit(request)
        } else {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: PhoneApp.upgradeTask)
        }
    }

    fileprivate func runBackgroundUpgrade(_ task: BGProcessingTask) {
        do { try loadLibrary() }
        catch {
            scheduleUpgrades(retry: true)
            task.setTaskCompleted(success: false)
            return
        }
        backgroundUpgrade = task
        task.expirationHandler = { [weak self] in
            DispatchQueue.main.async { self?.endBackgroundUpgrade(success: false) }
        }
        scheduleUpgrades()
        kick()
    }

    private func endBackgroundUpgrade(success: Bool) {
        guard let task = backgroundUpgrade else { return }
        backgroundUpgrade = nil
        task.setTaskCompleted(success: success)
    }

    private func kick() {
        guard !processing, let vault else { return }
        if backgroundUpgrade == nil && modelStatus(.tiny) == "ready",
           let visit = visits.first(where: { $0.segments.contains(where: { $0.status == "queued" }) }),
           let clip = visit.segments.first(where: { $0.status == "queued" }) {
            transcribe(clip, visit: visit, vault: vault, upgrade: nil)
        } else if !upgradesPaused && (state == "idle" || state == "paused") &&
                  (allowed || backgroundUpgrade != nil && onPower),
                  let index = visits.firstIndex(where: {
                      guard let job = $0.upgrade else { return false }
                      return !job.failed && (!job.chargingOnly || onPower) && modelStatus(job.model) == "ready"
                  }), var upgrade = visits[index].upgrade, visits[index].segments.indices.contains(upgrade.text.count) {
            var visit = visits[index]
            upgrade.attempts = (upgrade.attempts ?? 0) + 1
            visit.upgrade = upgrade
            do {
                try vault.save(visit)
                visits[index] = visit
                transcribe(visit.segments[upgrade.text.count], visit: visit, vault: vault, upgrade: upgrade)
            } catch {
                visits[index].upgrade?.failed = true
                endBackgroundUpgrade(success: false)
                errorMessage = "Couldn’t save the upgrade. Check storage and retry."
            }
        } else {
            endBackgroundUpgrade(success: true)
        }
    }

    private func transcribe(_ clip: PhoneSegment, visit: PhoneVisit, vault: VisitVault, upgrade: TranscriptUpgrade?) {
        processing = true
        processingClip = upgrade == nil ? clip.id : nil
        upgradeRunning = upgrade?.id
        let path = vault.model(upgrade?.model ?? .tiny)
        worker.async { [self] in
            let began = ContinuousClock.now
            var text: String?
            if let opus = try? vault.audio(clip, visit: visit) {
                if loadedModel != path {
                    if let speechModel { tuldmi_speech_close(speechModel) }
                    speechModel = nil
                    loadedModel = nil
                }
                if speechModel == nil {
                    speechModel = path.path.withCString { tuldmi_speech_open($0) }
                    if speechModel != nil { loadedModel = path }
                }
                if let speechModel {
                    let output = NativeOutput()
                    if opus.withUnsafeBytes({ bytes in
                        tuldmi_speech_transcribe(speechModel, bytes.bindMemory(to: UInt8.self).baseAddress,
                                                 bytes.count, output.context, NativeOutput.writeText)
                    }) { text = output.text.trimmingCharacters(in: .whitespacesAndNewlines) }
                }
            }
            let result = text
            let took = began.duration(to: .now).components
            let ms = took.seconds * 1_000 + took.attoseconds / 1_000_000_000_000_000
            DispatchQueue.main.async {
                if let upgrade {
                    self.completeUpgrade(visit.id, jobId: upgrade.id, clip: clip, text: result, ms: ms)
                } else {
                    self.complete(visitId: visit.id, clipId: clip.id, text: result)
                }
            }
        }
    }

    private func completeUpgrade(_ id: Int64, jobId: UUID, clip: PhoneSegment, text: String?, ms: Int64) {
        processing = false
        upgradeRunning = nil
        if let vault, let index = visits.firstIndex(where: { $0.id == id && $0.upgrade?.id == jobId }),
           var job = visits[index].upgrade {
            var visit = visits[index]
            if let text {
                job.text.append(text)
                job.processedMs += clip.durationMs
                job.wallMs += max(1, ms)
                job.attempts = nil
            } else {
                job.failed = true
            }
            if job.text.count == visit.segments.count {
                for index in visit.segments.indices { visit.segments[index].text = job.text[index] }
                visit.transcriptModel = job.model
                visit.upgrade = nil
            } else {
                visit.upgrade = job
            }
            do { try vault.save(visit); visits[index] = visit }
            catch {
                visits[index].upgrade?.failed = true
                errorMessage = "Couldn’t save the upgrade. Check storage and retry."
            }
        }
        if !visits.contains(where: { $0.upgrade?.failed == false }) { scheduleUpgrades() }
        kick()
        publish()
    }

    private func complete(visitId: Int64, clipId: Int64, text: String?) {
        processing = false
        processingClip = nil
        if let index = visits.firstIndex(where: { $0.id == visitId }),
           let clipIndex = visits[index].segments.firstIndex(where: { $0.id == clipId }) {
            var visit = visits[index]
            visit.segments[clipIndex].status = text == nil ? "failed" : "done"
            visit.segments[clipIndex].text = text
            do { try vault?.save(visit); visits[index] = visit }
            catch {
                errorMessage = "Couldn’t save local transcription. Reopen tuldMi to resume the queue."
                publish()
                return
            }
        }
        expire()
        kick()
        publish()
    }

    private func download(_ model: PhoneModel) {
        guard let vault, downloading == nil, modelStatus(model) == "missing",
              let url = URL(string: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/" + model.file)
        else { return }
        if let capacity = (try? vault.root.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage,
           capacity < model.bytes + 24_000_000 {
            lastMessage = "Free up storage before downloading this model."
            return
        }
        let destination = vault.model(model)
        downloading = model
        let session = URLSession(configuration: .ephemeral)
        session.downloadTask(with: url) { [weak self] file, response, _ in
            defer { session.finishTasksAndInvalidate() }
            var installed = false
            if let file, let response = response as? HTTPURLResponse, response.statusCode == 200 {
                do {
                    let input = try FileHandle(forReadingFrom: file)
                    defer { try? input.close() }
                    var hash = SHA256()
                    var bytes: Int64 = 0
                    while let chunk = try input.read(upToCount: 65_536), !chunk.isEmpty {
                        bytes += Int64(chunk.count)
                        guard bytes <= model.bytes else { throw VisitFailure.invalid }
                        hash.update(data: chunk)
                    }
                    let digest = hash.finalize().map { String(format: "%02x", $0) }.joined()
                    guard bytes == model.bytes, digest == model.sha256
                    else { throw VisitFailure.invalid }
                    try FileManager.default.moveItem(at: file, to: destination)
                    installed = true
                } catch {}
            }
            let result = installed
            DispatchQueue.main.async {
                self?.downloading = nil
                self?.lastMessage = result ? nil : "Couldn’t install the verified model. Check storage and try again."
                self?.kick()
                self?.publish()
            }
        }.resume()
    }

    private func replay(_ id: Int64) throws {
        guard state == "idle", let vault,
              let visit = visits.first(where: { $0.segments.contains(where: { $0.id == id }) }),
              let clip = visit.segments.first(where: { $0.id == id }),
              let format = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1)
        else { throw VisitFailure.invalid }
        releasePlayback()
        let data = try vault.audio(clip, visit: visit)
        let output = NativeOutput()
        let decoded = data.withUnsafeBytes { bytes in
            tuldmi_decode(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, output.context, NativeOutput.writePCM)
        }
        guard decoded, !output.pcm.isEmpty,
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(output.pcm.count)),
              let destination = buffer.floatChannelData?[0] else { throw VisitFailure.invalid }
        buffer.frameLength = buffer.frameCapacity
        output.pcm.withUnsafeBufferPointer { pcm in
            if let source = pcm.baseAddress { destination.update(from: source, count: pcm.count) }
        }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .spokenAudio)
        try session.setActive(true)
        let engine = AVAudioEngine()
        let node = AVAudioPlayerNode()
        engine.attach(node)
        engine.connect(node, to: engine.mainMixerNode, format: format)
        try engine.start()
        playback = (engine, node)
        playingId = id
        node.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [weak self, weak node] _ in
            DispatchQueue.main.async {
                guard let self, let node, self.playback?.1 === node else { return }
                if let next = self.playbackQueue.popFirst() {
                    do { try self.replay(next) }
                    catch { self.stopPlayback(); self.lastMessage = "Couldn’t play the rest of this visit." }
                } else {
                    self.stopPlayback()
                }
                self.publish()
            }
        }
        node.play()
    }

    private func replayVisit(_ id: Int64) throws {
        guard let visit = visits.first(where: { $0.id == id && $0.endedAt != nil }), let first = visit.segments.first else {
            throw VisitFailure.invalid
        }
        stopPlayback()
        playingVisitId = id
        playbackQueue = visit.segments.map(\.id).dropFirst()
        do { try replay(first.id) }
        catch { stopPlayback(); throw error }
    }

    private func stopPlayback() {
        playbackQueue = []
        playingVisitId = nil
        releasePlayback()
    }

    private func releasePlayback() {
        guard let (engine, node) = playback else { return }
        playback = nil
        playingId = nil
        node.stop()
        engine.stop()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func visitTranscript(_ id: Int64, plain: Bool) -> String? {
        guard let visit = visits.first(where: { $0.id == id && $0.endedAt != nil }),
              visit.segments.allSatisfy({ $0.status == "done" }) else { return nil }
        let lines = visit.segments.compactMap { segment -> String? in
            guard let text = segment.text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
            if plain { return text }
            let seconds = segment.offsetMs / 1_000
            let stamp = String(format: "%02lld:%02lld:%02lld", seconds / 3_600, seconds / 60 % 60, seconds % 60)
            return "[\(stamp)] Unknown speaker: \(text)"
        }.joined(separator: "\n")
        return lines.isEmpty ? nil : lines
    }

    private func copy(_ id: Int64, plain: Bool) {
        guard let lines = visitTranscript(id, plain: plain) else { return }
        UIPasteboard.general.setItems(
            [["public.utf8-plain-text": lines]],
            options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(300)]
        )
        lastMessage = "Transcript copied."
    }

    private func shareTranscript(_ id: Int64) {
        guard let text = visitTranscript(id, plain: false), presentedViewController == nil else { return }
        let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
        sheet.popoverPresentationController?.sourceView = view
        sheet.popoverPresentationController?.sourceRect = CGRect(x: view.bounds.midX, y: view.bounds.midY, width: 1, height: 1)
        present(sheet, animated: true)
    }

    private func scan(_ id: Int64) {
        guard state == "idle", !sending, scanning == nil,
              visits.contains(where: { $0.id == id && $0.endedAt != nil }) else { return }
        guard DataScannerViewController.isSupported else {
            lastMessage = "This iPhone doesn’t support scanning desktop pairing codes."
            return
        }
        AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
            DispatchQueue.main.async {
                guard let self, self.unlocked else { return }
                guard granted else {
                    self.lastMessage = "Allow camera access to scan the desktop’s pairing code."
                    self.publish()
                    return
                }
                if self.allowed { self.openScanner(id) }
                else { self.pendingScan = id }
            }
        }
    }

    private func openScanner(_ id: Int64) {
        guard allowed, state == "idle", !sending, scanning == nil,
              visits.contains(where: { $0.id == id && $0.endedAt != nil }) else { return }
        guard DataScannerViewController.isAvailable else {
            lastMessage = "The camera is unavailable. Check camera access in Settings."
            publish()
            return
        }
        let camera = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])])
        camera.delegate = self
        camera.modalPresentationStyle = .fullScreen
        let shell = UINavigationController(rootViewController: camera)
        shell.modalPresentationStyle = .fullScreen
        camera.navigationItem.title = "Scan desktop pairing code"
        camera.navigationItem.leftBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .cancel, target: self, action: #selector(cancelScan)
        )
        scanning = (camera, id)
        present(shell, animated: true) {
            do { try camera.startScanning() }
            catch {
                self.cancelScan()
                self.lastMessage = "Couldn’t start the camera."
                self.publish()
            }
        }
    }

    @objc private func cancelScan() {
        scanning?.0.stopScanning()
        scanning?.0.navigationController?.dismiss(animated: true)
        scanning = nil
    }

    func dataScanner(_ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem], allItems: [RecognizedItem]) {
        guard allowed, let (scanner, id) = scanning, scanner === dataScanner, let vault,
              let visit = visits.first(where: { $0.id == id }),
              let code = addedItems.compactMap({ item -> String? in
                  if case .barcode(let barcode) = item { return barcode.payloadStringValue }
                  return nil
              }).first
        else { return }
        cancelScan()
        sending = true
        lastMessage = "Sending visit to the desktop…"
        publish()
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let output = NativeOutput()
            if let body = try? vault.bundle(visit) {
                _ = code.withCString { qr in
                    body.withUnsafeBytes { bytes in
                        tuldmi_send_visit(qr, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count,
                                          output.context, NativeOutput.writeText)
                    }
                }
            } else {
                output.text = "Couldn’t prepare this visit for transfer."
            }
            DispatchQueue.main.async {
                guard let self else { return }
                self.sending = false
                if self.allowed { self.lastMessage = output.text }
                self.publish()
            }
        }
    }
}
