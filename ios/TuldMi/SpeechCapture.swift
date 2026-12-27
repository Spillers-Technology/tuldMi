import AVFoundation
import Foundation

private final class CapturedClips {
    var values: [(Int64, Int64, Data)] = []
}

final class SpeechCapture {
    private let engine = AVAudioEngine()
    private let native: OpaquePointer
    private let queue = DispatchQueue(label: "tuldmi.capture", qos: .userInitiated)
    private let pending = DispatchSemaphore(value: 16)
    private let onClips: ([(Int64, Int64, Data)]) -> Void
    private let onFailure: () -> Void
    private var recording = false

    init(
        vad: URL,
        onClips: @escaping ([(Int64, Int64, Data)]) -> Void,
        onFailure: @escaping () -> Void
    ) throws {
        guard let native = vad.path.withCString({ tuldmi_capture_open($0) }) else { throw VisitFailure.invalid }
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

    @MainActor func start(preferredInput: String?) async throws {
        let audio = AVAudioSession.sharedInstance()
        try audio.setCategory(.record, mode: .default, options: .allowBluetooth)
        try audio.setActive(true)
        do {
            if let preferredInput {
                guard let port = audio.availableInputs?.first(where: { $0.uid == preferredInput })
                else { throw VisitFailure.unavailable }
                try audio.setPreferredInput(port)
                let deadline = ContinuousClock.now + .seconds(3)
                while audio.currentRoute.inputs.first?.uid != preferredInput {
                    guard ContinuousClock.now < deadline else { throw VisitFailure.unavailable }
                    try await Task.sleep(for: .milliseconds(75))
                }
            } else {
                try audio.setPreferredInput(nil)
            }
            try Task.checkCancellation()
            let microphone = engine.inputNode
            let input = microphone.outputFormat(forBus: 0)
            guard input.sampleRate > 0, input.channelCount > 0,
                  let output = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false),
                  let converter = AVAudioConverter(from: input, to: output) else { throw VisitFailure.unavailable }
            microphone.installTap(onBus: 0, bufferSize: 2048, format: input) { [weak self] buffer, _ in
                self?.convert(buffer, converter: converter, output: output)
            }
            do { try engine.start() }
            catch { microphone.removeTap(onBus: 0); throw error }
            recording = true
        } catch {
            try? audio.setActive(false, options: .notifyOthersOnDeactivation)
            throw error
        }
    }

    private func convert(_ buffer: AVAudioPCMBuffer, converter: AVAudioConverter, output: AVAudioFormat) {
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
        queue.async { [self] in
            defer { pending.signal() }
            if !push(samples) { onFailure() }
        }
    }

    private func push(_ samples: [Float], flush: Bool = false) -> Bool {
        let clips = CapturedClips()
        let ok = samples.withUnsafeBufferPointer { pcm in
            tuldmi_capture_push(native, pcm.baseAddress, pcm.count, flush, Unmanaged.passUnretained(clips).toOpaque()) {
                context, offset, duration, bytes, count in
                guard let context, let bytes else { return }
                Unmanaged<CapturedClips>.fromOpaque(context).takeUnretainedValue().values.append((
                    offset, duration, Data(bytes: bytes, count: count)
                ))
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

    deinit { tuldmi_capture_close(native) }
}
