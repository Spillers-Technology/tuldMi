import AVFoundation
import AudioToolbox
import Foundation

struct PhoneCaptureClip {
    let offset: Int64
    let duration: Int64
    let audio: Data
    var stems: [Data] = []
}

private final class CapturedClips {
    var values: [PhoneCaptureClip] = []
}

final class SpeechCapture {
    private let engine = AVAudioEngine()
    private let native: OpaquePointer
    private let choice: String
    let dual: Bool
    private var channelMap: [Int32]?
    private var assignedChannels: [AVAudioSessionChannelDescription] = []
    private(set) var inputNames: [String] = []
    private var lastInputFrame: AVAudioFramePosition?
    private let levelLock = NSLock()
    private var inputLevels: [Float] = []
    private var identicalSamples = 0
    private var duplicateFeed = false
    private let queue = DispatchQueue(label: "tuldmi.capture", qos: .userInitiated)
    private let pending = DispatchSemaphore(value: 16)
    private let onClips: ([PhoneCaptureClip]) -> Void
    private let onFailure: () -> Void
    private var recording = false

    init(
        vad: URL, choice: String,
        onClips: @escaping ([PhoneCaptureClip]) -> Void,
        onFailure: @escaping () -> Void
    ) throws {
        let dual = choice == "both" || choice.hasPrefix("stereo:")
        guard let native = vad.path.withCString({ dual ? tuldmi_dual_open($0) : tuldmi_capture_open($0) })
        else { throw VisitFailure.invalid }
        self.dual = dual
        self.choice = choice
        self.native = native
        self.onClips = onClips
        self.onFailure = onFailure
    }

    @MainActor static func listInputs() throws -> [AVAudioSessionPortDescription] {
        let audio = AVAudioSession.sharedInstance()
        try audio.setCategory(.playAndRecord, mode: .default, options: [.mixWithOthers, .allowBluetooth])
        try audio.setActive(true)
        defer { try? audio.setActive(false, options: .notifyOthersOnDeactivation) }
        return audio.availableInputs ?? []
    }

    @MainActor func start(pinned: [String], pin: ([String]) throws -> Void) async throws {
        let audio = AVAudioSession.sharedInstance()
        do {
            if dual {
                let receiver = choice.hasPrefix("stereo:")
                let route = try await DualInputRoute.open(receiver: receiver, selected: receiver ? String(choice.dropFirst(7)) : nil, pinned: pinned)
                guard route.inputs.count >= 2 else { throw RouteError(message: "This receiver provides one mixed channel. Choose its single-mic input to continue.") }
                try pin(route.ports.map(\.uid))
                assignedChannels = Array(route.inputs.prefix(2))
                inputNames = receiver ? ["Left channel", "Right channel"] : route.ports.map(\.portName)
            } else {
                try audio.setCategory(.record, mode: .default, options: .allowBluetooth)
                try audio.setActive(true)
                let preferredInput = choice == "system" ? nil : choice
                try await preferInput(preferredInput, audio: audio)
                inputNames = audio.currentRoute.inputs.first.map { [$0.portName] } ?? []
            }
            try Task.checkCancellation()
            let microphone = engine.inputNode
            let count: AVAudioChannelCount = dual ? 2 : 1
            let input: AVAudioFormat
            if dual {
                guard let unit = microphone.audioUnit,
                      let client = AVAudioFormat(standardFormatWithSampleRate: microphone.inputFormat(forBus: 0).sampleRate, channels: count)
                else { throw VisitFailure.unavailable }
                let map = try DualInputRoute.channelMap(for: assignedChannels)
                let status = map.withUnsafeBytes { bytes in
                    AudioUnitSetProperty(unit, kAudioOutputUnitProperty_ChannelMap, kAudioUnitScope_Input, 1,
                                         bytes.baseAddress, UInt32(bytes.count))
                }
                guard status == noErr else { throw RouteError(message: "iOS could not route both microphones independently.") }
                channelMap = map
                input = client
            } else {
                input = microphone.outputFormat(forBus: 0)
            }
            guard input.sampleRate > 0, input.channelCount > 0,
                  let output = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: count, interleaved: false),
                  let converter = AVAudioConverter(from: input, to: output) else { throw VisitFailure.unavailable }
            microphone.installTap(onBus: 0, bufferSize: 2048, format: input) { [weak self] buffer, time in
                self?.convert(buffer, at: time, converter: converter, output: output)
            }
            do { try engine.start() }
            catch { microphone.removeTap(onBus: 0); throw error }
            recording = true
        } catch {
            try? audio.setActive(false, options: .notifyOthersOnDeactivation)
            throw error
        }
    }

    @MainActor private func preferInput(_ preferredInput: String?, audio: AVAudioSession) async throws {
        if let preferredInput {
                guard let port = audio.availableInputs?.first(where: { $0.uid == preferredInput })
                else { throw VisitFailure.unavailable }
                try audio.setPreferredInput(port)
                let deadline = ContinuousClock.now + .seconds(3)
                while audio.currentRoute.inputs.first?.uid != preferredInput {
                    guard ContinuousClock.now < deadline else { throw VisitFailure.unavailable }
                    try await Task.sleep(for: .milliseconds(75))
                }
        } else { try audio.setPreferredInput(nil) }
    }

    @MainActor func isOnSelectedRoute() -> Bool {
        if let channelMap {
            return (try? DualInputRoute.channelMap(for: assignedChannels)) == channelMap
        }
        return choice == "system" || AVAudioSession.sharedInstance().currentRoute.inputs.first?.uid == choice
    }

    func levels() -> [Float] { levelLock.withLock { inputLevels } }
    func hasDuplicateFeed() -> Bool { levelLock.withLock { duplicateFeed } }

    private func convert(_ buffer: AVAudioPCMBuffer, at time: AVAudioTime, converter: AVAudioConverter, output: AVAudioFormat) {
        if dual && time.isSampleTimeValid {
            let gap = lastInputFrame.map { time.sampleTime - $0 } ?? 0
            lastInputFrame = time.sampleTime + AVAudioFramePosition(buffer.frameLength)
            if abs(gap) > AVAudioFramePosition(buffer.format.sampleRate / 10) { onFailure(); return }
        }
        guard pending.wait(timeout: .now()) == .success else {
            onFailure()
            return
        }
        let frames = ceil(Double(buffer.frameLength) * 16_000 / buffer.format.sampleRate) + 32
        guard let converted = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: AVAudioFrameCount(frames)) else {
            pending.signal()
            onFailure()
            return
        }
        var given = false
        var error: NSError?
        let status = converter.convert(to: converted, error: &error) { _, flag in
            if given { flag.pointee = .noDataNow; return nil }
            given = true
            flag.pointee = .haveData
            return buffer
        }
        guard status != .error, let pcm = converted.floatChannelData?[0] else {
            pending.signal()
            onFailure()
            return
        }
        let samples = Array(UnsafeBufferPointer(start: pcm, count: Int(converted.frameLength)))
        let right = dual ? converted.floatChannelData.map {
            Array(UnsafeBufferPointer(start: $0[1], count: Int(converted.frameLength)))
        } : nil
        queue.async { [self] in
            defer { pending.signal() }
            if let right {
                let levels = [samples, right].map { samples in
                    sqrt(sqrt(samples.reduce(Float.zero) { $0 + $1 * $1 } / Float(max(samples.count, 1))))
                }
                let (signal, difference) = zip(samples, right).reduce((Float.zero, Float.zero)) { totals, pair in
                    let delta = pair.0 - pair.1
                    return (totals.0 + pair.0 * pair.0 + pair.1 * pair.1, totals.1 + delta * delta)
                }
                if signal > Float(max(samples.count, 1)) * 0.000_01 {
                    identicalSamples = difference < signal * 0.000_05 ? identicalSamples + samples.count : 0
                }
                let duplicate = identicalSamples >= 8_000
                levelLock.withLock { inputLevels = levels; duplicateFeed = duplicate }
                if duplicate && choice == "both" { onFailure(); return }
            }
            if !push(samples, right: right) { onFailure() }
        }
    }

    private func push(_ samples: [Float], right: [Float]? = nil, flush: Bool = false) -> Bool {
        let clips = CapturedClips()
        let context = Unmanaged.passUnretained(clips).toOpaque()
        let ok = samples.withUnsafeBufferPointer { pcm in
            if dual {
                let right = right ?? []
                guard right.count == pcm.count else { return false }
                return right.withUnsafeBufferPointer { second in
                    tuldmi_dual_push(native, pcm.baseAddress, second.baseAddress, pcm.count, flush, context) {
                        context, offset, duration, mixed, mixedCount, a, aCount, b, bCount in
                        guard let context, let mixed, let a, let b else { return }
                        Unmanaged<CapturedClips>.fromOpaque(context).takeUnretainedValue().values.append(PhoneCaptureClip(
                            offset: offset, duration: duration, audio: Data(bytes: mixed, count: mixedCount),
                            stems: [Data(bytes: a, count: aCount), Data(bytes: b, count: bCount)]))
                    }
                }
            }
            return tuldmi_capture_push(native, pcm.baseAddress, pcm.count, flush, context) {
                context, offset, duration, bytes, count in
                guard let context, let bytes else { return }
                Unmanaged<CapturedClips>.fromOpaque(context).takeUnretainedValue().values.append(PhoneCaptureClip(
                    offset: offset, duration: duration, audio: Data(bytes: bytes, count: count)))
            }
        }
        if !clips.values.isEmpty { onClips(clips.values) }
        return ok
    }

    func ownsEngine(_ object: Any?) -> Bool { (object as? AVAudioEngine) === engine }

    func stop(after: @escaping () -> Void) {
        if recording {
            engine.inputNode.removeTap(onBus: 0)
            engine.stop()
            recording = false
        }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        queue.async { [self] in
            if !push([], flush: true) { onFailure() }
            DispatchQueue.main.async(execute: after)
        }
    }

    deinit { if dual { tuldmi_dual_close(native) } else { tuldmi_capture_close(native) } }
}
