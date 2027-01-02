// Sends files to a computer. Reading, packing and sending go on at the same time, each with the next file.
import Foundation

/// One file. An entry of the photo library can have several: a RAW and a JPEG, or the picture and the video of a Live Photo.
struct Piece: Identifiable, @unchecked Sendable {
    var id: String
    var owner: String               // what it belongs to in the library
    var name: String
    var date: Date?
    var size: Int64                 // about; 0 if it isn't known
    var fetch: (URL) async throws -> Void   // writes the file there
}

enum Stage: Equatable {
    case waiting, reading, packing, sending, checking
    case done(saved: Int64), have, cloud
    case failed(String)
    var over: Bool { switch self { case .done, .have, .cloud, .failed: return true; default: return false } }
    var safe: Bool { switch self { case .done, .have: return true; default: return false } }
}

enum News {
    case state(Piece, Stage, size: Int64, sha: String)
    case bytes(Int64)               // went over the connection
    case line(String?)              // what the connection is waiting for, or nil if it works
    case name(Computer)             // what is known about the computer now
    case info([String: Any])        // what the computer says about itself
}

/// Lets a few through at a time.
actor Gate {
    private var free: Int
    private var line: [CheckedContinuation<Void, Never>] = []
    init(_ n: Int) { free = n }
    func enter() async {
        if free > 0 { free -= 1 } else { await withCheckedContinuation { line.append($0) } }
    }
    func leave() { if line.isEmpty { free += 1 } else { line.removeFirst().resume() } }
}

/// How many bytes of temporary files there may be. One file is always allowed, however large it is.
actor Room {
    private let most: Int64
    private var used: Int64 = 0
    private var line: [(Int64, CheckedContinuation<Void, Never>)] = []
    init(_ n: Int64) { most = n }
    func take(_ n: Int64) async {
        if line.isEmpty, used == 0 || used + n <= most { used += n } else { await withCheckedContinuation { line.append((n, $0)) } }
    }
    func give(_ n: Int64) {
        used -= n
        while let (n, c) = line.first, used == 0 || used + n <= most { line.removeFirst(); used += n; c.resume() }
    }
}

/// The connection, which is made again as often as it takes.
actor Line {
    private var computer: Computer
    private let device: String, name: String
    private let tell: @Sendable (News) -> Void
    private var link: Link?
    private var making: Task<Link, Error>?

    init(_ c: Computer, device: String, name: String, tell: @escaping @Sendable (News) -> Void) { (computer, self.device, self.name, self.tell) = (c, device, name, tell) }

    func get() async throws -> Link {
        if let l = link, !l.gone { return l }
        if let m = making { return try await m.value }
        let m = Task { try await make() }
        making = m
        defer { making = nil }
        return try await withTaskCancellationHandler { try await m.value } onCancel: { m.cancel() }
    }

    private func make() async throws -> Link {
        for round in 0... {
            try Task.checkCancellation()
            tell(.line(round == 0 ? "Connecting to \(computer.name)..." : "Looking for \(computer.name)..."))
            if let l = try? await Search.connect(computer, wide: round % 3 == 1) {
                do {
                    var c = computer
                    try await l.greet(&c, device: device, name: name)
                    computer = c
                    link = l
                    tell(.name(computer))
                    tell(.info(l.hello))
                    tell(.line(nil))
                    return l
                } catch Trouble.lost { l.close() } catch { l.close(); throw error }
            }
            try await Task.sleep(nanoseconds: round < 3 ? 500_000_000 : 2_000_000_000)
        }
        throw Trouble.lost
    }

    /// A question that can be asked again if the connection is lost before the answer.
    func ask(_ m: [String: Any]) async throws -> [String: Any] {
        while true {
            do { return try await get().ask(m) } catch Trouble.lost { try Task.checkCancellation() }
        }
    }

    func close() { making?.cancel(); link?.close(); link = nil }
}

/// Looks at the folders on a computer, and makes new ones.
final class Browser: Sendable {
    struct Listing: Equatable, Sendable { var root: String, names: [String], more: Bool }
    static let old = "Fotarka on the computer can't do this yet. Install version 1.20.0 or later there."
    private let line: Line

    init(_ c: Computer, device: String, name: String, tell: @escaping @Sendable (News) -> Void) { line = Line(c, device: device, name: name, tell: tell) }

    private func ask(_ what: String, _ path: [String], _ name: String? = nil) async throws -> [String: Any] {
        guard try await line.get().can("folders") else { throw Trouble.other(Browser.old) }
        var m: [String: Any] = ["do": what, "into": path]
        if let name { m["name"] = name }
        return try await line.ask(m)
    }

    func list(_ path: [String]) async throws -> Listing {
        let r = try await ask("folders", path)
        return Listing(root: r["root"] as? String ?? "", names: r["names"] as? [String] ?? [], more: r["more"] as? Bool ?? false)
    }

    /// The name that it has now: not every sign is possible on a computer. If there was one with this name already, it is that one.
    func make(_ name: String, in path: [String]) async throws -> String {
        guard let n = try await ask("make", path, name)["name"] as? String else { throw Trouble.lost }
        return n
    }

    func close() async { await line.close() }
}

final class Sender: @unchecked Sendable {
    private let choices: Choices, goal: Goal, line: Line, tell: @Sendable (News) -> Void, folder: URL
    private let sending = Gate(1), packing = Gate(1), reading = Gate(1), ahead = Gate(6)
    private let room: Room
    private let lock = NSLock()
    private var plan: Plan
    private var ended: Error?
    private let step = 1 << 20, window = 12
    var threads: () -> UInt32? = { Engine.threads(hot: false) }

    init(_ computer: Computer, _ choices: Choices, _ goal: Goal = Goal(), device: String, name: String, plan: Plan = Plan(), folder: URL, room: Int64 = 1 << 30, tell: @escaping @Sendable (News) -> Void) {
        (self.choices, self.goal, self.tell, self.folder, self.plan, self.room) = (choices, goal, tell, folder, plan, Room(room))
        line = Line(computer, device: device, name: name, tell: tell)
    }

    var learned: Plan { lock.withLock { plan } }

    /// Sends all of them. It only throws for what ends everything: no room, or a computer that doesn't know us any more.
    func run(_ pieces: [Piece]) async throws {
        try? FileManager.default.removeItem(at: folder)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let first = try await line.get()
        guard first.hello["ready"] as? Bool == true else { await line.close(); throw Trouble.other("The folder for received files can't be reached on the computer. Choose one there.") }
        if let into = goal.path {
            do {
                guard first.can("folders") else { throw Trouble.other("\(Browser.old) Or choose \"Automatic\" under \"Save in\".") }
                _ = try await line.ask(["do": "folders", "into": into]) // it says so now if the folder isn't there any more, and not for each file
            } catch { await line.close(); throw error }
        }
        let beat = Task { [line] in // the computer hears something, also while this device packs a long video
            while !Task.isCancelled {
                try await Task.sleep(nanoseconds: 25_000_000_000)
                _ = try? await line.get().ask(["do": "state"])
            }
        }
        defer { beat.cancel() }
        await withTaskGroup(of: Void.self) { g in
            for p in pieces {
                await ahead.enter()
                if Task.isCancelled || failed != nil { await ahead.leave(); break }
                let need = max(p.size, 1)
                await room.take(need)
                await reading.enter() // one after the other, in their order
                g.addTask { [self] in
                    await one(p)
                    await room.give(need)
                    await ahead.leave()
                }
            }
        }
        await line.close()
        if let e = failed { throw e }
        try Task.checkCancellation()
    }

    private var failed: Error? { lock.withLock { ended } }

    private func one(_ p: Piece) async {
        let place = folder.appendingPathComponent(UUID().uuidString), fm = FileManager.default
        var size = p.size, sha = "", held = true
        defer { try? fm.removeItem(at: place) }
        let say = { (s: Stage) in self.tell(.state(p, s, size: size, sha: sha)) }
        do {
            try? fm.createDirectory(at: place.appendingPathComponent("out"), withIntermediateDirectories: true)
            let file = place.appendingPathComponent(Sender.local(p.name))
            say(.reading)
            do {
                try Task.checkCancellation()
                if let free = try? folder.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage, free > 0, free < p.size + 300_000_000 {
                    throw Trouble.other("There is not enough free space on this device to prepare this file.")
                }
                try await p.fetch(file)
                size = (try fm.attributesOfItem(atPath: file.path)[.size] as? NSNumber)?.int64Value ?? 0
                sha = try checksum(file)
            } catch { held = false; await reading.leave(); throw error }
            held = false
            await reading.leave()
            if choices.skipKnown, try await known(p, size, sha) { return say(.have) }
            let asked = Date()

            var packed: URL?
            await packing.enter()
            if lock.withLock({ plan.packHere(p.name, size: size, way: choices.way) }), !Task.isCancelled, failed == nil, let threads = threads() {
                say(.packing)
                let began = Date()
                packed = try? await Engine.pack(file, to: place.appendingPathComponent("out"), trust: choices.computerChecks, threads: threads)
                let left = packed.flatMap { (try? fm.attributesOfItem(atPath: $0.path)[.size] as? NSNumber)?.int64Value } ?? size
                if !Task.isCancelled { lock.withLock { plan.packed(Plan.kind(p.name), size: size, left: left, seconds: Date().timeIntervalSince(began)) } }
            }
            await packing.leave()
            try Task.checkCancellation()
            let sent = try await send(p, file, packed, size, sha, asked, say)
            say(sent < 0 ? .have : .done(saved: max(0, size - sent)))
        } catch {
            if held { await reading.leave() }
            switch error {
            case Trouble.cloud: say(.cloud)
            case is CancellationError, Trouble.stopped: say(.waiting)
            case Trouble.full, Trouble.unknown:
                lock.withLock { ended = ended ?? error }
                say(.failed(error.localizedDescription))
            default: say(Task.isCancelled ? .waiting : .failed(error.localizedDescription))
            }
        }
    }

    /// A name that the file system here takes. The computer gets the real one.
    static func local(_ name: String) -> String {
        var n = name.replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: ":", with: "_")
        while n.utf8.count > 180 { n.removeFirst() }
        return n.isEmpty || n.hasPrefix(".") ? "file" + n : n
    }

    /// Does the computer have it already? If a folder was chosen, it also puts it there.
    private func known(_ p: Piece, _ size: Int64, _ sha: String) async throws -> Bool {
        guard let into = goal.path, goal.fill else {
            return (try await line.ask(["do": "have", "files": [["size": size, "sha": sha] as [String: Any]]])["have"] as? [Bool])?.first ?? false
        }
        var m: [String: Any] = ["do": "put", "into": into, "name": p.name, "group": p.owner, "size": size, "sha": sha]
        if let d = p.date { m["date"] = d.timeIntervalSince1970 }
        return try await line.ask(m)["have"] as? Bool ?? false
    }

    /// How many bytes were sent for this file, or -1 if the computer has it already. Whatever happens to the connection, it goes on.
    private func send(_ p: Piece, _ file: URL, _ packed: URL?, _ size: Int64, _ sha: String, _ asked: Date, _ say: (Stage) -> Void) async throws -> Int64 {
        var packed = packed, wasted: Int64 = 0, tries = 0
        var sum = try packed.map(checksum) ?? sha
        while true {
            try Task.checkCancellation()
            if let e = failed { throw e }
            do {
                let source = packed ?? file
                let total = (try FileManager.default.attributesOfItem(atPath: source.path)[.size] as? NSNumber)?.int64Value ?? 0
                await sending.enter()
                let end: Answer
                do {
                    if choices.skipKnown, Date().timeIntervalSince(asked) > 0.1, try await known(p, size, sha) { // another device may have sent it meanwhile
                        await sending.leave()
                        return -1
                    }
                    say(.sending)
                    end = try await upload(p, source, packed != nil, size, sha, total, sum)
                } catch { await sending.leave(); throw error }
                await sending.leave()
                say(.checking)
                let r = try await end.get()
                return r["have"] as? Bool == true ? -1 : total + wasted
            } catch Trouble.lost { continue } catch Trouble.again {
                if packed == nil { throw Trouble.other("The computer could not check this file.") }
                wasted = (try? packed.flatMap { try FileManager.default.attributesOfItem(atPath: $0.path)[.size] as? NSNumber }?.int64Value) ?? 0
                (packed, sum) = (nil, sha)
            } catch Trouble.refused(let why) {
                tries += 1
                if tries > 2 { throw Trouble.refused(why) }
                try await Task.sleep(nanoseconds: 500_000_000)
            }
        }
    }

    private func upload(_ p: Piece, _ source: URL, _ packed: Bool, _ size: Int64, _ sha: String, _ total: Int64, _ sum: String) async throws -> Answer {
        try Task.checkCancellation()
        let link = try await line.get()
        var m: [String: Any] = ["do": "begin", "name": p.name, "group": p.owner, "size": size, "sha": sha, "bytes": total, "packed": packed, "sum": sum]
        if let d = p.date { m["date"] = d.timeIntervalSince1970 }
        if let into = goal.path { m["into"] = into }
        let r = try await link.ask(m)
        guard let id = r["id"] as? Int, var at = (r["at"] as? NSNumber)?.int64Value else { throw Trouble.lost }
        let f = try FileHandle(forReadingFrom: source)
        defer { try? f.close() }
        try f.seek(toOffset: UInt64(at))
        var busy: [(Answer, Int)] = [], began = Date(), sent: Int64 = 0
        do {
            while at < total || !busy.isEmpty {
                try Task.checkCancellation()
                if at < total, busy.count < window {
                    guard let d = try f.read(upToCount: step), !d.isEmpty else { throw Trouble.other("This file changed while it was being sent.") }
                    busy.append((link.send(["do": "data", "id": id, "at": at], d), d.count))
                    at += Int64(d.count)
                    continue
                }
                let (a, n) = busy.removeFirst()
                _ = try await a.get()
                sent += Int64(n)
                tell(.bytes(Int64(n)))
                let s = Date().timeIntervalSince(began)
                if s > 1 || at == total && busy.isEmpty {
                    lock.withLock { plan.sent(sent, seconds: s) }
                    (began, sent) = (Date(), 0)
                }
            }
        } catch {
            if case Trouble.lost = error {} else { link.send(["do": "drop", "id": id]) }
            throw error
        }
        return link.send(["do": "end", "id": id])
    }

    /// Asks the computer to read a file again, all of it, before it is deleted here. Returns why it has to stay, or nil if it is safe.
    func sure(_ size: Int64, _ sha: String) async -> String? {
        for _ in 0..<3 {
            do { return try await line.get().ask(["do": "sure", "size": size, "sha": sha])["ok"] as? Bool == true ? nil : "The computer isn't sure." }
            catch Trouble.lost { continue } catch { return error.localizedDescription }
        }
        return "The computer could not be reached."
    }
    func close() async { await line.close() }
}
