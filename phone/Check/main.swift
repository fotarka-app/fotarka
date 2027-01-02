// Tries the part without a screen, on a Mac: tests/phone_app.py starts it. check LINK FOLDER WAY [computerChecks skipKnown] sends all files of the folder.
import CoreImage
import Foundation

setvbuf(stdout, nil, _IOLBF, 0)
let args = CommandLine.arguments
func fail(_ s: String) -> Never { print("error\t\(s)"); exit(1) }

if args.count == 2, args[1] == "plan" {
    var p = Plan(), good = true
    func check(_ s: String, _ ok: Bool) { print((ok ? "PASS  " : "FAIL  ") + s); good = good && ok }
    check("the first file goes as it is: the speed isn't known yet", !p.packHere("a.jpg", size: 5_000_000, way: .automatic))
    check("unless the least data is wanted", p.packHere("a.JPEG", size: 5_000_000, way: .least))
    check("photos that are compressed well already never are", !p.packHere("a.HEIC", size: 5_000_000, way: .least))
    check("nothing is packed here if the computer does it", !p.packHere("a.dng", size: 5_000_000, way: .fastest))
    p.sent(50_000_000, seconds: 1)
    check("on a fast network it goes as it is", !p.packHere("a.jpg", size: 5_000_000, way: .automatic))
    var q = Plan()
    q.sent(2_000_000, seconds: 1)
    check("on a slow one it is packed", q.packHere("a.jpg", size: 5_000_000, way: .automatic))
    q.packed("jpg", size: 900_000_000, left: 895_000_000, seconds: 30)
    check("not if it turns out that nothing is gained", !q.packHere("a.jpg", size: 5_000_000, way: .automatic))
    var s = Plan()
    s.sent(2_000_000, seconds: 1)
    s.packed("jpg", size: 100_000_000, left: 80_000_000, seconds: 500)
    check("nor if this device is slower than the network", !s.packHere("a.jpg", size: 5_000_000, way: .automatic))
    check("with little memory fewer parts work at once", Engine.fitting(1_250_000_000, cores: 6) == 4 && Engine.fitting(3_000_000_000, cores: 6) == 6 && Engine.fitting(600_000_000, cores: 6) == 1)
    check("and with too little nothing is packed here", Engine.fitting(500_000_000, cores: 6) == nil)
    exit(good ? 0 : 1)
}
if args.count > 2, args[1] == "qr" { // can the camera's own reader read our codes?
    let d = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])!
    for f in args[2...] { print("qr\t\(f)\t\((d.features(in: CIImage(contentsOf: URL(fileURLWithPath: f))!).first as? CIQRCodeFeature)?.messageString ?? "")") }
    exit(0)
}
guard args.count >= 4, var computer = try? Computer(link: args[1]), let way = Way(rawValue: args[3]) else { fail("what?") }
if let k = ProcessInfo.processInfo.environment["KEY"] { (computer.key, computer.code) = (k, nil) }
var choices = Choices(way: way)
if args.count > 5 { (choices.computerChecks, choices.skipKnown) = (args[4] == "1", args[5] == "1") }
let top = URL(fileURLWithPath: args[2]), names = try! FileManager.default.contentsOfDirectory(atPath: top.path).sorted()
let pieces = names.map { n in
    let u = top.appendingPathComponent(n), a = try! FileManager.default.attributesOfItem(atPath: u.path)
    return Piece(id: n, owner: n.components(separatedBy: ".")[0], name: n, date: a[.modificationDate] as? Date, size: (a[.size] as! NSNumber).int64Value) { to in try FileManager.default.copyItem(at: u, to: to) }
}
let began = Date(), sent = NSLock()
var total: Int64 = 0
let env = ProcessInfo.processInfo.environment
var goal = Goal()
if let into = env["INTO"] { goal.choose(into.isEmpty ? [] : into.components(separatedBy: "/")) }
goal.fill = env["FILL"] != "0"
let sender = Sender(computer, choices, goal, device: env["DEVICE"] ?? "mac", name: "Check", folder: FileManager.default.temporaryDirectory.appendingPathComponent("fotarka check \(getpid())")) { n in
    switch n {
    case .state(let p, let s, let size, let sha): print("state\t\(p.name)\t\(s)\t\(size)\t\(sha)")
    case .bytes(let n): sent.withLock { total += n }
    case .line(let s): print("line\t\(s ?? "-")")
    case .name(let c): print("key\t\(c.key ?? "")\t\(c.name)\t\(c.addresses)")
    case .info(let i): print("info\t\(i["keep"] ?? "")")
    }
}
let work = Task {
    if env["BROWSE"] != nil { // makes each of these folders, and says what is there
        let b = Browser(computer, device: "mac", name: "Check") { n in if case .name(let c) = n { print("key\t\(c.key ?? "")") } }
        do {
            var at: [String] = []
            for n in env["BROWSE"]!.components(separatedBy: "/") where !n.isEmpty { at.append(try await b.make(n, in: at)); print("made\t\(at.joined(separator: "/"))") }
            at = []
            while true {
                let l = try await b.list(at)
                print("list\t\(l.root)\t\(at.joined(separator: "/"))\t\(l.names.joined(separator: "|"))")
                guard let n = l.names.first else { break }
                at.append(n)
            }
        } catch { print("error\t\(error.localizedDescription)"); exit(3) }
        await b.close()
        exit(0)
    }
    do { try await sender.run(pieces) } catch { print("error\t\(error.localizedDescription)"); exit(3) }
    print(String(format: "sent\t%lld\t%.2f", total, Date().timeIntervalSince(began)))
    var used = rusage()
    getrusage(RUSAGE_SELF, &used)
    print("memory\t\(used.ru_maxrss)")
    if ProcessInfo.processInfo.environment["SURE"] != nil {
        for n in names {
            let u = top.appendingPathComponent(n)
            print("sure\t\(n)\t\(await sender.sure((try! FileManager.default.attributesOfItem(atPath: u.path)[.size] as! NSNumber).int64Value, try! checksum(u)) ?? "true")")
        }
    }
    exit(0)
}
if let s = ProcessInfo.processInfo.environment["STOP"].flatMap(Double.init) { DispatchQueue.main.asyncAfter(deadline: .now() + s) { work.cancel(); DispatchQueue.main.asyncAfter(deadline: .now() + 5) { fail("it doesn't stop") } } }
dispatchMain()
