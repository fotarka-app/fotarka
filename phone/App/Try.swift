// Only in the build for simulated devices that the tests make: it does by itself what a person would do. Not in the .ipa.
#if TRY
import Photos
import SwiftUI

enum Try {
    @MainActor static func go(_ model: Model) async {
        let e = ProcessInfo.processInfo.environment
        func say(_ s: String) {
            let u = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appendingPathComponent("try.txt")
            try? (((try? String(contentsOf: u, encoding: .utf8)) ?? "") + s + "\n").write(to: u, atomically: true, encoding: .utf8)
        }
        guard let steps = e["TRY"] else { return }
        if let w = e["WAY"].flatMap(Way.init) { model.kept.choices.way = w }
        for s in steps.components(separatedBy: ",") {
            switch s {
            case "pair":
                guard let c = try? Computer(link: e["LINK"] ?? "") else { say("error link"); return }
                await model.pair(c)
                say("pair \(model.computer?.name ?? "none") \(model.trouble?.text ?? "")")
                model.trouble = nil
            case "scan": // what the camera does when it sees a code
                model.scanning = true
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                model.scanned = e["LINK"]
                model.scanning = false
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                let root = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow?.rootViewController }.first
                say("scan asks=\(root?.presentedViewController is UIAlertController)")
            case "send":
                _ = await Library.ask()
                say("library \(Library.all().count)")
                model.sendNew()
                while model.run?.going == true { try? await Task.sleep(nanoseconds: 100_000_000) }
                if let r = model.run { say("sent files=\(r.total) done=\(r.done) had=\(r.had) wrong=\(r.wrong.count) cloud=\(r.cloud) network=\(r.sent) saved=\(r.saved) error=\(r.error ?? "-") \(r.wrong.map { "\($0.name): \($0.state)" })") }
            case "count":
                try? await Task.sleep(nanoseconds: 1_000_000_000) // (what is being counted already ends first)
                model.count()
                for _ in 0..<100 where model.fresh == nil { try? await Task.sleep(nanoseconds: 200_000_000) }
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                say("new \(model.fresh ?? -1)")
            case "sure": // everything that is needed before something is deleted, without deleting it
                let all = await model.there(), (good, bad) = await model.sure(all) { _ in }
                say("sure library=\(Library.all().count) there=\(all.count) good=\(good.count) bad=\(bad.count) \(Set(bad))")
            case "make": // a new folder on the computer, and then one in it, as with the button
                let s = Shelf(model)
                for n in (e["FOLDER"] ?? "").components(separatedBy: "/") { await s.make(n) }
                say("make goal=\(model.goal.title) at=\(s.at) names=\(s.list?.names ?? []) \(s.wrong ?? "-")")
                await s.back(to: 0)
                say("root \(s.list?.root ?? "-"): \(s.list?.names ?? [])")
                s.close()
            case "automatic": model.goal.choose(nil)
            case "all": // everything once more, also what was sent
                model.send({ var a: [PHAsset] = []; Library.all().enumerateObjects { x, _, _ in a.append(x) }; return a }())
                while model.run?.going == true { try? await Task.sleep(nanoseconds: 100_000_000) }
                if let r = model.run { say("all files=\(r.total) done=\(r.done) had=\(r.had) wrong=\(r.wrong.count) network=\(r.sent) error=\(r.error ?? "-")") }
            case "folder": model.page = .folder
            case "new": model.page = .new
            case "choose": model.page = .choose
            case "free": model.page = .free
            case "options": model.page = .options
            case "sending": model.page = .sending
            case "home": model.page = nil
            case "wait": try? await Task.sleep(nanoseconds: 4_000_000_000)
            default: say("?\(s)")
            }
            say("did \(s)")
        }
    }
}
#endif
