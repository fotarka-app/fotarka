// What the app knows and does. The screens only show it.
import BackgroundTasks
import Photos
import SwiftUI

@MainActor
final class Model: ObservableObject {
    struct Kept: Codable {
        var computers: [Computer] = []
        var active: String?
        var choices = Choices()
        var device = UUID().uuidString
        var name = ""
        var goals: [String: Goal]?  // for each computer. (Optional: what an older version has saved doesn't have it)
    }
    struct Trouble1: Identifiable { let id = UUID(); var title: String, text: String }

    @Published var kept: Kept { didSet { save() } }
    @Published var ledger = Ledger()
    @Published var page: Page?
    @Published var run: Run?
    @Published var trouble: Trouble1?
    @Published var offered: Computer?       // a code that was scanned: asked about before anything happens
    @Published var scanning = false
    var scanned: String?
    @Published var pairing = false
    @Published var fresh: Int?              // how many photos the computer doesn't have; nil as long as they are being counted
    private let folder: URL
    private var writing: Task<Void, Never>?
    private var plan = Plan()
    private var last: (@Sendable (@escaping @Sendable (Int, Int) -> Void) -> ([Piece], [String: Double]))?

    enum Page: Hashable { case new, choose, folder, sending, free, options }

    init() {
        let fm = FileManager.default
        folder = (try? fm.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)) ?? fm.temporaryDirectory
        kept = (try? JSONDecoder().decode(Kept.self, from: Data(contentsOf: folder.appendingPathComponent("settings.json")))) ?? Kept()
        ledger = (try? JSONDecoder().decode(Ledger.self, from: Data(contentsOf: folder.appendingPathComponent("sent.json")))) ?? Ledger()
        if kept.name.isEmpty { kept.name = UIDevice.current.name }
        try? fm.removeItem(at: temporary) // if iOS ended the app while it was sending
    }

    private func save() {
        try? JSONEncoder().encode(kept).write(to: folder.appendingPathComponent("settings.json"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    private func keepLedger() {
        let l = ledger, to = folder.appendingPathComponent("sent.json"), before = writing
        writing = Task.detached(priority: .utility) { await before?.value; try? JSONEncoder().encode(l).write(to: to, options: .atomic) }
    }

    var computer: Computer? { kept.computers.first { $0.id == kept.active } ?? kept.computers.first }
    var goal: Goal {
        get { computer.flatMap { kept.goals?[$0.id] } ?? Goal() }
        set { if let c = computer { kept.goals = (kept.goals ?? [:]).merging([c.id: newValue]) { $1 } } }
    }
    var temporary: URL { FileManager.default.temporaryDirectory.appendingPathComponent("sending") }

    // -- pairing
    func offer(_ text: String) {
        do { offered = try Computer(link: text); pairing = false } catch { trouble = .init(title: "This code can't be used", text: error.localizedDescription) }
    }

    func pair(_ c: Computer) async {
        pairing = true
        defer { pairing = false }
        do {
            var l: Link?
            for _ in 0..<4 where l == nil { l = try? await Search.connect(c, wide: false) } // (the first time, iOS asks about the local network meanwhile)
            guard let l else {
                throw Trouble.other("\(c.name) can't be reached. Are both on the same Wi-Fi, or is the computer connected to this device's hotspot? "
                    + "Also look in Settings, Privacy & Security, Local Network: Fotarka must be switched on there. On the computer, its firewall must allow Fotarka on private networks.")
            }
            defer { l.close() }
            var c = c
            c.key = nil
            try await l.greet(&c, device: kept.device, name: kept.name)
            kept.computers.removeAll { $0.id == c.id }
            kept.computers.insert(c, at: 0)
            kept.active = c.id
            count()
        } catch { trouble = .init(title: "Not paired", text: error.localizedDescription) }
    }

    func forget(_ c: Computer) {
        kept.computers.removeAll { $0.id == c.id }
        kept.goals?[c.id] = nil
        for k in ledger.entries.keys { ledger.entries[k]!.there.remove(c.id) }
        keepLedger()
        count()
    }

    // -- what is new
    func count() {
        guard let c = computer, Library.allowed else { fresh = nil; return }
        let l = ledger
        Task {
            fresh = await Task.detached(priority: .utility) { Model.new(l, c.id).count }.value
        }
    }

    nonisolated static func new(_ l: Ledger, _ computer: String) -> [PHAsset] {
        var out: [PHAsset] = []
        Library.all().enumerateObjects { a, _, _ in if !l.has(a, computer) { out.append(a) } }
        return out
    }

    // -- making room here
    /// What could be deleted: only what was sent completely, and wasn't changed since.
    func there() async -> [(PHAsset, [Ledger.File])] {
        guard Library.allowed, let c = computer?.id else { return [] }
        let l = ledger
        return await Task.detached(priority: .userInitiated) {
            var out: [(PHAsset, [Ledger.File])] = []
            Library.all().enumerateObjects { a, _, _ in
                guard l.has(a, c), a.canPerform(.delete), let e = l.entries[a.localIdentifier] else { return }
                let now = Library.files(a, edits: true).map(\.1)
                if !now.isEmpty, now.allSatisfy({ e.files[$0] != nil }) { out.append((a, Array(e.files.values))) }
            }
            return out
        }.value
    }

    /// Those of which the computer has just read every file again, and why it couldn't confirm the others.
    func sure(_ which: [(PHAsset, [Ledger.File])], tell: (Int) -> Void) async -> ([PHAsset], [String]) {
        guard let c = computer else { return ([], which.map { _ in "There is no computer." }) }
        let s = Sender(c, kept.choices, device: kept.device, name: kept.name, folder: temporary) { _ in }
        var good: [PHAsset] = [], bad: [String] = []
        for (k, (a, files)) in which.enumerated() {
            if Task.isCancelled { break }
            var why = files.isEmpty ? "Nothing is known about them." : nil
            for f in files where why == nil { why = await s.sure(f.size, f.sha) }
            if why == nil { good.append(a) } else if !Task.isCancelled { bad.append(why!) }
            tell(k + 1)
        }
        await s.close()
        return (good, bad)
    }

    // -- sending
    func sendNew() {
        guard let c = computer else { return }
        let l = ledger
        start { Model.new(l, c.id) }
    }

    func send(_ all: [PHAsset]) { start { all } }

    private func start(_ which: @escaping @Sendable () -> [PHAsset]) {
        let c = kept.choices
        begin { tell in
            let all = which()
            var out: [Piece] = []
            for (k, a) in all.enumerated() {
                if Task.isCancelled { break }
                out += Library.pieces(a, c)
                if k % 50 == 0 { tell(k, all.count) }
            }
            return (out, Dictionary(all.map { ($0.localIdentifier, $0.modificationDate?.timeIntervalSince1970 ?? 0) }, uniquingKeysWith: { a, _ in a }))
        }
    }

    func send(files: [URL]) {
        begin { _ in
            var out: [Piece] = []
            for u in files {
                let open = u.startAccessingSecurityScopedResource(), fm = FileManager.default
                defer { if open { u.stopAccessingSecurityScopedResource() } }
                let folder = (try? u.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true
                let all = folder ? (fm.enumerator(at: u, includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey, .contentModificationDateKey])?.compactMap { $0 as? URL } ?? []) : [u]
                for f in all {
                    guard let v = try? f.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey, .contentModificationDateKey]), v.isRegularFile == true else { continue }
                    out.append(Piece(id: f.path, owner: f.path, name: f.lastPathComponent, date: v.contentModificationDate, size: Int64(v.fileSize ?? 0)) { to in
                        let open = u.startAccessingSecurityScopedResource()
                        defer { if open { u.stopAccessingSecurityScopedResource() } }
                        var wrong: NSError?, other: Error?
                        NSFileCoordinator().coordinate(readingItemAt: f, error: &wrong) { do { try fm.copyItem(at: $0, to: to) } catch { other = error } }
                        if let e = wrong ?? other { throw Trouble.other("This file can't be read: \(e.localizedDescription)") }
                    })
                }
            }
            return (out, [:])
        }
    }

    /// The same once more. What has arrived isn't sent again.
    func again() { if let last { begin(last) } }

    private func begin(_ make: @escaping @Sendable (@escaping @Sendable (Int, Int) -> Void) -> ([Piece], [String: Double])) {
        guard run?.going != true, let c = computer else { return }
        last = make
        let r = Run(c, self)
        run = r
        page = .sending
        r.start(make, plan, temporary)
    }

    /// Everything of this photo is on the computer.
    fileprivate func safe(_ done: [(String, Double, [String: Ledger.File])], _ computer: String) {
        for d in done { ledger.add(d.0, changed: d.1, d.2, computer) }
        keepLedger()
    }
    func know(_ c: Computer) { if let k = kept.computers.firstIndex(where: { $0.id == c.id }), kept.computers[k] != c { kept.computers[k] = c } }
    fileprivate func over(_ p: Plan) { plan = p; count() }
}

/// One transfer, from the choice of the files to the last answer.
@MainActor
final class Run: ObservableObject {
    struct Row: Identifiable { var id: String, name: String, state: Stage }
    let computer: Computer, goal: Goal
    private unowned let model: Model
    @Published var going = true
    @Published var text = "Looking at the files..."
    @Published var line: String?
    @Published var rows: [Row] = []          // what is being worked on, and what was last
    @Published var wrong: [Row] = []
    @Published var total = 0
    @Published var done = 0
    @Published var had = 0
    @Published var cloud = 0
    @Published var size: Int64 = 0
    @Published var finished: Int64 = 0
    @Published var sent: Int64 = 0
    @Published var saved: Int64 = 0
    @Published var speed = 0.0
    @Published var left: TimeInterval?
    @Published var error: String?
    private var work: Task<Void, Never>?
    private let lock = NSLock()
    private var timer: Timer?
    private var seen: [(Date, Int64, Int64)] = []
    private var changed: [String: Double] = [:], open: [String: Int] = [:], files: [String: [String: Ledger.File]] = [:], bad = Set<String>()

    init(_ c: Computer, _ m: Model) { (computer, goal, model) = (c, m.goal, m) }

    var part: Double { size > 0 ? min(1, Double(finished) / Double(size)) : 0 }

    func start(_ make: @escaping @Sendable (@escaping @Sendable (Int, Int) -> Void) -> ([Piece], [String: Double]), _ plan: Plan, _ folder: URL) {
        UIApplication.shared.isIdleTimerDisabled = true
        Background.begin(self)
        timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.look() } }
        let choices = model.kept.choices, device = model.kept.device, name = model.kept.name
        work = Task {
            let tell = { @Sendable (n: Int, of: Int) in Task { @MainActor in self.text = "Looking at the files: \(n) of \(of)" }; return () }
            let (pieces, changed) = await Task.detached(priority: .userInitiated) { make(tell) }.value
            self.changed = changed
            for p in pieces { open[p.owner, default: 0] += 1 }
            (total, size) = (pieces.count, pieces.reduce(0) { $0 + max($1.size, 1) })
            text = pieces.isEmpty ? "There is nothing to send." : ""
            let s = Sender(computer, choices, goal, device: device, name: name, plan: plan, folder: folder) { [weak self] n in self?.hear(n) }
            s.threads = { Engine.threads(hot: ProcessInfo.processInfo.thermalState.rawValue >= ProcessInfo.ThermalState.serious.rawValue) } // it is getting hot
            if !pieces.isEmpty {
                do { try await s.run(pieces) } catch is CancellationError {} catch { self.error = error.localizedDescription }
            }
            end(s.learned)
        }
    }

    func stop() {
        text = "Stopping..."
        work?.cancel()
    }

    private func end(_ p: Plan) {
        look()
        timer?.invalidate()
        (going, line, left, speed) = (false, nil, nil, 0)
        rows.removeAll { !$0.state.over }
        if text == "Stopping..." { text = "Stopped. What has arrived is safe, and the rest continues from there the next time." }
        UIApplication.shared.isIdleTimerDisabled = false
        Background.end(self)
        model.over(p)
    }

    nonisolated private func hear(_ n: News) { lock.withLock { inbox.append(n) } }
    nonisolated(unsafe) private var inbox: [News] = []

    private func look() {
        let all = lock.withLock { let a = inbox; inbox = []; return a }
        var ready: [(String, Double, [String: Ledger.File])] = []
        for n in all {
            switch n {
            case .bytes(let b): sent += b
            case .line(let s): line = s
            case .name(let c): model.know(c)
            case .info: break
            case .state(let p, let s, let real, let sha):
                if let k = rows.firstIndex(where: { $0.id == p.id }) { rows[k].state = s } else { rows.insert(Row(id: p.id, name: p.name, state: s), at: 0) }
                guard s.over else { continue }
                done += 1
                finished += max(p.size, 1)
                switch s {
                case .done(let less): saved += less
                case .have: had += 1
                case .cloud: cloud += 1
                case .failed: wrong.append(Row(id: p.id, name: p.name, state: s))
                default: break
                }
                if s.safe { files[p.owner, default: [:]][p.name] = .init(size: real, sha: sha) } else { bad.insert(p.owner) }
                open[p.owner]! -= 1
                if open[p.owner] == 0, let f = files.removeValue(forKey: p.owner), !bad.contains(p.owner), let t = changed[p.owner] { ready.append((p.owner, t, f)) }
            }
        }
        if !ready.isEmpty { model.safe(ready, computer.id) }
        if rows.count > 60 { rows = rows.filter { !$0.state.over } + rows.filter { $0.state.over }.prefix(40) }
        let now = Date()
        seen.append((now, sent, finished))
        while seen.count > 2, now.timeIntervalSince(seen[1].0) > 8 { seen.removeFirst() }
        let s = now.timeIntervalSince(seen[0].0)
        if s > 1 {
            speed = Double(sent - seen[0].1) / s
            let pace = Double(finished - seen[0].2) / s
            left = pace > 0 && finished > 0 ? Double(size - finished) / pace : nil
        }
        Background.tell(self)
    }
}

/// Going on when another app is in front. iOS gives every app about half a minute; from iOS 26 on a transfer that the user began may go on, and is shown with its progress.
@MainActor
enum Background {
    private static var short = UIBackgroundTaskIdentifier.invalid
    private static var current: AnyObject?
    private static weak var run: Run?
    private static var id: String? { (Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String])?.first }

    private static var ready = false

    private static func prepare() {
        #if compiler(>=6.2)
        if #available(iOS 26.0, *), let id, !ready {
            ready = true
            BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: .main) { t in
                MainActor.assumeIsolated {
                    guard let t = t as? BGContinuedProcessingTask else { return t.setTaskCompleted(success: false) }
                    guard run?.going == true else { return t.setTaskCompleted(success: true) }
                    current = t
                    t.progress.totalUnitCount = 1000
                    t.expirationHandler = { // no more time: it goes on when the app is opened again
                        t.setTaskCompleted(success: false)
                        Task { @MainActor in if current === t { current = nil } }
                    }
                }
            }
        }
        #endif
    }

    static func begin(_ r: Run) {
        run = r
        short = UIApplication.shared.beginBackgroundTask { stopShort() }
        #if compiler(>=6.2)
        if #available(iOS 26.0, *), let id {
            prepare()
            let q = BGContinuedProcessingTaskRequest(identifier: id, title: "Sending to \(r.computer.name)", subtitle: "Starting")
            try? BGTaskScheduler.shared.submit(q) // where it isn't possible, the app has to stay open
        }
        #endif
    }

    static func tell(_ r: Run) {
        #if compiler(>=6.2)
        if #available(iOS 26.0, *), let t = current as? BGContinuedProcessingTask {
            t.progress.completedUnitCount = Int64(r.part * 1000)
            t.updateTitle("Sending to \(r.computer.name)", subtitle: "\(r.done) of \(r.total) files")
        }
        #endif
    }

    static func end(_ r: Run) {
        #if compiler(>=6.2)
        if #available(iOS 26.0, *), let t = current as? BGContinuedProcessingTask { t.setTaskCompleted(success: r.error == nil) }
        #endif
        current = nil
        stopShort()
    }

    private static func stopShort() {
        if short != .invalid { UIApplication.shared.endBackgroundTask(short) }
        short = .invalid
    }
}
