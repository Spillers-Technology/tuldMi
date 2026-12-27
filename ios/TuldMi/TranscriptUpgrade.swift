import Foundation

enum PhoneModel: String, Codable, CaseIterable {
    case tiny, small, large

    var file: String {
        switch self {
        case .tiny: "ggml-tiny.en.bin"
        case .small: "ggml-small.en.bin"
        case .large: "ggml-large-v3-turbo-q5_0.bin"
        }
    }

    var bytes: Int64 {
        switch self {
        case .tiny: 77_704_715
        case .small: 487_614_201
        case .large: 574_041_195
        }
    }

    var sha256: String {
        switch self {
        case .tiny: "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f"
        case .small: "c6138d6d58ecc8322097e0f987c32f1be8bb0a18532a3f88f734d1bbf9c41e5d"
        case .large: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2"
        }
    }

    func upgrades(_ current: PhoneModel?) -> Bool {
        self == .small && (current == nil || current == .tiny) || self == .large && current != .large
    }
}

struct TranscriptUpgrade: Codable {
    let id: UUID
    let model: PhoneModel
    let chargingOnly: Bool
    var text: [String] = []
    var processedMs: Int64 = 0
    var wallMs: Int64 = 0
    var failed = false
    var attempts: Int? = nil

    // A newly queued job needs its own identity even if an old clip is still running.
    // Decoding also restores that identity for work resumed after launch.
    init(model: PhoneModel, chargingOnly: Bool) {
        self.id = UUID()
        self.model = model
        self.chargingOnly = chargingOnly
    }

    func snapshot(_ visit: PhoneVisit, running: Bool) -> [String: Any] {
        let remaining = visit.segments.dropFirst(text.count).reduce(Int64(0)) { $0 + $1.durationMs }
        let eta = processedMs > 0 ? Double(wallMs) * Double(remaining) / Double(processedMs) : nil
        return ["visitId": visit.id, "model": model.rawValue, "chargingOnly": chargingOnly,
                "total": visit.segments.count, "done": text.count, "etaMs": eta as Any? ?? NSNull(),
                "state": failed ? "failed" : running ? "working" : "waiting"]
    }
}
