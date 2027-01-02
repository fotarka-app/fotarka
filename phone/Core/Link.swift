// The connection to a computer. source/phone.py is the other end, and describes the messages.
import CryptoKit
import Foundation
import Network

enum Trouble: Error, LocalizedError {
    case lost                       // the connection, or there was none
    case refused(String)            // the computer says why
    case again(String)              // what was packed here is no good: it wants the original
    case full(String)               // no room there
    case unknown(String)            // it doesn't know this device any more
    case stopped
    case cloud                      // the file is only in iCloud
    case other(String)

    var errorDescription: String? {
        switch self {
        case .lost: return "The connection to the computer was lost."
        case .refused(let s), .again(let s), .full(let s), .unknown(let s), .other(let s): return s
        case .stopped: return "Stopped."
        case .cloud: return "This file is only in iCloud."
        }
    }
}

/// A computer that this device was paired with.
struct Computer: Codable, Identifiable, Equatable {
    var name: String
    var addresses: [String]
    var port: UInt16
    var print: Data                 // the checksum of its certificate: nobody else can answer in its place
    var key: String?                // what we show it from the second time on
    var code: String?               // and the first time
    var last: Date?
    var id: String { print.base64EncodedString() }

    /// What a QR code says: fotarka://pair?v=1&n=NAME&a=ADDRESSES&h=HOST&p=PORT&f=CHECKSUM&c=CODE
    init(link: String) throws {
        let wrong = Trouble.other("This is not a code of Fotarka.")
        guard let u = URLComponents(string: link.trimmingCharacters(in: .whitespacesAndNewlines)), u.scheme?.lowercased() == "fotarka", u.host == "pair" else { throw wrong }
        var q: [String: String] = [:]
        for i in u.queryItems ?? [] { q[i.name] = (i.value ?? "").replacingOccurrences(of: "+", with: " ") }
        guard q["v"] == "1" else { throw Trouble.other("This code is from another version of Fotarka. Update the older one.") }
        var f = (q["f"] ?? "").replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        while f.count % 4 != 0 { f += "=" }
        guard let print = Data(base64Encoded: f), print.count == 32, let port = UInt16(q["p"] ?? ""), port > 0, let code = q["c"], !code.isEmpty else { throw wrong }
        (self.print, self.port, self.code) = (print, port, code)
        name = q["n"].flatMap { $0.isEmpty ? nil : $0 } ?? "Computer"
        addresses = ((q["a"] ?? "").components(separatedBy: ",") + [q["h"] ?? ""]).filter { !$0.isEmpty && $0 != ".local" }
    }
}

/// An answer that is still on its way.
final class Answer: @unchecked Sendable {
    private let lock = NSLock()
    private var result: Result<[String: Any], Error>?
    private var waiting: CheckedContinuation<[String: Any], Error>?

    func set(_ r: Result<[String: Any], Error>) {
        lock.lock()
        guard result == nil else { return lock.unlock() }
        result = r
        let w = waiting
        waiting = nil
        lock.unlock()
        w?.resume(with: r)
    }

    /// Only one may wait for it. Who is stopped doesn't wait any longer.
    func get() async throws -> [String: Any] {
        let m: [String: Any] = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { c in
                lock.lock()
                if let r = result { lock.unlock(); c.resume(with: r) } else { waiting = c; lock.unlock() }
            }
        } onCancel: { set(.failure(CancellationError())) }
        if m["ok"] as? Bool == true { return m }
        let why = m["why"] as? String ?? "The computer refused this."
        if m["again"] as? Bool == true { throw Trouble.again(why) }
        if m["unknown"] as? Bool == true { throw Trouble.unknown(why) }
        if m["stop"] as? Bool == true { throw Trouble.full(why) }
        throw Trouble.refused(why)
    }
}

final class Link: @unchecked Sendable {
    private let queue = DispatchQueue(label: "link", qos: .userInitiated)
    private let connection: NWConnection
    private var number = 0
    private var waiting: [Int: Answer] = [:]
    private var opened: CheckedContinuation<Void, Error>?
    private(set) var dead = false
    private(set) var hello: [String: Any] = [:]
    let host: String

    private init(host: String, port: UInt16, print: Data) {
        let tls = NWProtocolTLS.Options(), o = tls.securityProtocolOptions
        sec_protocol_options_set_min_tls_protocol_version(o, .TLSv13)
        sec_protocol_options_set_verify_block(o, { _, trust, done in
            let t = sec_trust_copy_ref(trust).takeRetainedValue()
            let first = (SecTrustCopyCertificateChain(t) as? [SecCertificate])?.first
            done(first.map { Data(SHA256.hash(data: SecCertificateCopyData($0) as Data)) == print } ?? false)
        }, queue)
        let tcp = NWProtocolTCP.Options()
        (tcp.noDelay, tcp.enableKeepalive, tcp.keepaliveIdle, tcp.keepaliveInterval, tcp.keepaliveCount, tcp.connectionTimeout) = (true, true, 10, 5, 4, 8)
        self.host = host
        connection = NWConnection(host: NWEndpoint.Host(host), port: NWEndpoint.Port(rawValue: port)!, using: NWParameters(tls: tls, tcp: tcp))
    }

    /// Connects, and makes sure that it is the right computer. Nothing secret was said yet.
    static func reach(_ host: String, _ port: UInt16, _ print: Data, seconds: Double) async throws -> Link {
        let l = Link(host: host, port: port, print: print)
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
                l.queue.async {
                    if l.dead { return c.resume(throwing: Trouble.lost) }
                    l.opened = c
                    l.connection.stateUpdateHandler = { s in
                        switch s {
                        case .ready:
                            l.opened?.resume()
                            l.opened = nil
                            l.listen()
                        case .failed, .cancelled: l.end()
                        default: break // (waiting: there may be no network yet, or no permission)
                        }
                    }
                    l.connection.start(queue: l.queue)
                    l.queue.asyncAfter(deadline: .now() + seconds) { if l.opened != nil { l.end() } }
                }
            }
            return l
        } onCancel: { l.close() }
    }

    func close() { queue.async { self.end() } }

    private func end() {
        guard !dead else { return }
        dead = true
        connection.cancel()
        opened?.resume(throwing: Trouble.lost)
        opened = nil
        let all = waiting
        waiting = [:]
        all.values.forEach { $0.set(.failure(Trouble.lost)) }
    }

    var gone: Bool { queue.sync { dead } }

    private func listen() {
        connection.receive(minimumIncompleteLength: 8, maximumLength: 8) { [self] head, _, _, _ in
            guard let head, head.count == 8 else { return end() }
            let n = head.reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
            let words = Int(n >> 32), more = Int(n & 0xFFFF_FFFF)
            guard words > 0, words <= 1 << 20, more == 0 else { return end() }
            connection.receive(minimumIncompleteLength: words, maximumLength: words) { [self] data, _, _, _ in
                guard let data, data.count == words, let m = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let n = m["n"] as? Int else { return end() }
                waiting.removeValue(forKey: n)?.set(.success(m))
                listen()
            }
        }
    }

    /// Sends a question, after everything that was sent before. The answer comes later.
    @discardableResult
    func send(_ m: [String: Any], _ data: Data = Data()) -> Answer {
        let a = Answer()
        queue.sync {
            guard !dead else { return a.set(.failure(Trouble.lost)) }
            number += 1
            var m = m
            m["n"] = number
            guard let words = try? JSONSerialization.data(withJSONObject: m) else { return a.set(.failure(Trouble.other("This can't be sent."))) }
            waiting[number] = a
            var head = Data()
            for v in [UInt32(words.count), UInt32(data.count)] { withUnsafeBytes(of: v.bigEndian) { head.append(contentsOf: $0) } }
            connection.send(content: head + words, isComplete: false, completion: .contentProcessed { [weak self] e in if e != nil { self?.end() } })
            if !data.isEmpty { connection.send(content: data, isComplete: false, completion: .contentProcessed { [weak self] e in if e != nil { self?.end() } }) }
        }
        return a
    }

    func ask(_ m: [String: Any]) async throws -> [String: Any] { try await send(m).get() }

    /// Does Fotarka on the computer know this? Older versions don't say anything about it.
    func can(_ what: String) -> Bool { (hello["can"] as? [String])?.contains(what) == true }

    /// Says who we are. The first time the computer gives us a key for the next times.
    func greet(_ c: inout Computer, device: String, name: String) async throws {
        var m: [String: Any] = ["do": "hello", "version": 1, "device": device, "name": name]
        if let k = c.key { m["key"] = k } else { m["code"] = c.code ?? "" }
        hello = try await ask(m)
        if let k = hello["key"] as? String { (c.key, c.code) = (k, nil) }
        if let n = hello["computer"] as? String, !n.isEmpty { c.name = n }
        let now = hello["addresses"] as? [String] ?? [], names = c.addresses.filter { $0.hasSuffix(".local") }
        c.addresses = Array(([host] + now + names).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }.prefix(10))
        c.last = Date()
    }
}

/// Finds a computer: first where it was, then, if its address changed, among everything on the same network.
enum Search {
    static func connect(_ c: Computer, wide: Bool) async throws -> Link {
        if let l = await first(c.addresses, c, seconds: 6, most: 16) { return l }
        if wide, let l = await first(neighbours().filter { !c.addresses.contains($0) }, c, seconds: 2.5, most: 48) { return l }
        try Task.checkCancellation()
        throw Trouble.lost
    }

    private static func first(_ hosts: [String], _ c: Computer, seconds: Double, most: Int) async -> Link? {
        await withTaskGroup(of: Link?.self) { g in
            var rest = hosts.makeIterator(), found: Link?
            for _ in 0..<most { if let h = rest.next() { g.addTask { try? await Link.reach(h, c.port, c.print, seconds: seconds) } } }
            while let r = await g.next() {
                if let r { if found == nil { found = r; g.cancelAll() } else { r.close() } }
                else if found == nil, !Task.isCancelled, let h = rest.next() { g.addTask { try? await Link.reach(h, c.port, c.print, seconds: seconds) } }
            }
            return found
        }
    }

    /// All addresses of the networks that this device is in, if they are small.
    static func neighbours() -> [String] {
        var out: [String] = [], all: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&all) == 0 else { return [] }
        defer { freeifaddrs(all) }
        var p = all
        while let i = p {
            defer { p = i.pointee.ifa_next }
            let up = Int32(i.pointee.ifa_flags)
            guard let a = i.pointee.ifa_addr, a.pointee.sa_family == UInt8(AF_INET), let m = i.pointee.ifa_netmask, up & IFF_UP != 0, up & IFF_LOOPBACK == 0, up & IFF_POINTOPOINT == 0 else { continue }
            let read = { (s: UnsafeMutablePointer<sockaddr>) in s.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { UInt32(bigEndian: $0.pointee.sin_addr.s_addr) } }
            let own = read(a), mask = read(m), count = ~mask
            guard count > 1, count < 1024, own >> 16 != 0xA9FE else { continue }
            for k in 1..<count {
                let v = own & mask | k
                out.append("\(v >> 24).\(v >> 16 & 255).\(v >> 8 & 255).\(v & 255)")
            }
        }
        return out
    }
}
