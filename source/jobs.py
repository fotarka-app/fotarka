"""Work that Windows starts by itself: checking archives, and packing new photos of watched folders.
Windows' Task Scheduler runs "Fotarka.exe --job ID". Nothing stays in memory in between."""
import datetime, json, os, subprocess, sys, tempfile, threading, time, uuid
from xml.sax.saxutils import escape
import options, system
from system import HIDE, WINDOWS

FILE = os.path.join(options.FOLDER, "jobs.json")
REPORTS = os.path.join(options.FOLDER, "reports")
KEPT = os.path.join(options.FOLDER, "kept.tsv")  # files that can't be made smaller: not tried again every time


AGAIN = (".mov", ".mxf", ".png", ".cr3", ".raf", ".rw2", ".orf", ".ori", ".pef")


def kept_line(p, s):
    """How such a file is remembered. Version 1.6 learned more about these kinds, so what older versions left gets another try: theirs have no 6 at the end."""
    return f"{p}\t{s.st_size}\t{s.st_mtime_ns}" + ("\t6" if p.lower().endswith(AGAIN) else "")

# Switched off since 1.18.0: Microsoft Defender quarantines an unsigned program that makes scheduled tasks. What is saved is started by the user instead.
# To bring it back, set this to True, and schedule again what has the mark "off".
SCHEDULE = False
GROUP = os.environ.get("FOTARKA_TASKS") or "Fotarka"
OLD_GROUP = os.environ.get("FOTARKA_TASKS_OLD") or "ARW Packer"
KINDS = {"check": "Check the integrity of .fka files", "pack": "Compress new photos and videos"}
EVERY = {"hour": "every hour", "day": "every day", "week": "every week", "month": "every month"}
DAYS = ("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")


def load():
    try:
        with open(FILE, encoding="utf-8") as f:
            all = json.load(f)
        return [{**new(j["kind"]), **j} for j in all if j["kind"] in KINDS and isinstance(j["id"], str) and isinstance(j["folders"], list)]
    except (ValueError, TypeError, KeyError):  # damaged: kept, not written over
        options.aside(FILE)
        return []
    except OSError:
        return []


def save(jobs):
    options.write(FILE, json.dumps(jobs, indent=1))


def new(kind):
    return dict(home="Fotarka", id=uuid.uuid4().hex[:8], kind=kind, folders=[], every="month" if kind == "check" else "day", time="02:00", day=1,
                full=0, repair=1, battery=0, out="", copy="", last="", bad=0)


def command():
    """This program: the .exe, or Python with the script."""
    if getattr(sys, "frozen", False):
        return sys.executable, ""
    if not WINDOWS:
        return sys.executable, f'"{os.path.join(os.path.dirname(os.path.abspath(__file__)), "app.pyw")}" '
    w = os.path.join(os.path.dirname(sys.executable), "pythonw.exe")
    return w, f'"{os.path.join(os.path.dirname(os.path.abspath(__file__)), "app.pyw")}" '


def when(job):
    """The part of the task that says when, for Windows."""
    start = f"2026-01-01T{job['time']}:00"
    if job["every"] == "hour":
        return f"<TimeTrigger><Repetition><Interval>PT1H</Interval></Repetition><StartBoundary>{start}</StartBoundary></TimeTrigger>"
    how = {"day": "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>",
           "week": f"<ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek><{DAYS[(int(job['day']) - 1) % 7]}/></DaysOfWeek></ScheduleByWeek>",
           "month": f"<ScheduleByMonth><DaysOfMonth><Day>{min(28, int(job['day']))}</Day></DaysOfMonth><Months>" + "".join(f"<{m}/>" for m in (
               "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December")) + "</Months></ScheduleByMonth>"}[job["every"]]
    return f"<CalendarTrigger><StartBoundary>{start}</StartBoundary>{how}</CalendarTrigger>"


def schtasks(*args):
    r = subprocess.run(["schtasks", *args], capture_output=True, encoding="oem", errors="replace", creationflags=HIDE)
    return "" if r.returncode == 0 else (r.stderr or r.stdout).strip() or "Windows refused this."


def schedule(job):
    """Creates or changes the task in Windows. Returns an error text, or nothing."""
    exe, script = command()
    xml = (f'<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">'
           f"<RegistrationInfo><Description>Fotarka: {escape(KINDS[job['kind']])}</Description></RegistrationInfo><Triggers>{when(job)}</Triggers>"
           "<Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>"
           f"<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>{'false' if job.get('battery') else 'true'}</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"
           "<StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>7</Priority></Settings>"
           f"<Actions Context=\"Author\"><Exec><Command>{escape(exe)}</Command><Arguments>{escape(script)}--job {job['id']}</Arguments></Exec></Actions></Task>")
    fd, name = tempfile.mkstemp(suffix=".xml", prefix="fotarka_")
    try:
        with open(fd, "w", encoding="utf-16") as f:
            f.write(xml)
        return schtasks("/Create", "/F", "/TN", f"{GROUP}\\{job['id']}", "/XML", name)
    finally:
        options.gone(name)


def missing(job):
    """What is gone of planned work, for the user. Nothing if all is there."""
    if not os.path.exists(command()[0]):
        return f"{command()[0]} is no longer there. Check the history of your antivirus program."
    if SCHEDULE and schtasks("/Query", "/TN", f"{GROUP}\\{job['id']}"):
        return "Windows no longer has this task. Your antivirus program may have removed it. To schedule it again, change it and save it."
    return ""


def unschedule(job):
    if not WINDOWS:
        return ""
    if job.get("home") != "Fotarka":  # not taken over from ARW Packer yet
        return schtasks("/Delete", "/F", "/TN", f"{OLD_GROUP}\\{job['id']}")
    return schtasks("/Delete", "/F", "/TN", f"{GROUP}\\{job['id']}")


def ours(job):
    """Does Windows have this task, and does it start this copy of the program?"""
    r = subprocess.run(["schtasks", "/Query", "/TN", f"{GROUP}\\{job['id']}", "/XML"], capture_output=True, encoding="oem", errors="replace", creationflags=HIDE)
    return r.returncode == 0 and escape(command()[0].lower()) in r.stdout.lower()


def switch_off():
    """Tasks that an older version made in Windows for this copy of the program are removed there. They stay in the list. Returns those that were removed."""
    if SCHEDULE or not WINDOWS:
        return []
    done, gone = set(), []
    for j in load():
        if j["home"] == "Fotarka" and not j.get("off"):
            if ours(j):
                if unschedule(j):
                    continue  # tried again the next time
                gone.append(j)
            done.add(j["id"])
    if done:
        with options.alone("jobs"):
            save([{**j, "off": 1} if j["id"] in done else j for j in load()])
    return gone


def take_over():
    """Planned work of ARW Packer, which came with its settings, is done by this program from now on."""
    if not SCHEDULE:
        return
    all = load()
    old = [j for j in all if j.get("home") != "Fotarka"]
    for j in old:
        if not schedule(j):
            j["home"] = "Fotarka"
            schtasks("/Delete", "/F", "/TN", f"{OLD_GROUP}\\{j['id']}")
    if old:
        save(all)


def remove_tasks():
    """For the uninstaller: only tasks that start this copy of the program."""
    for job in load():
        if ours(job):
            schtasks("/Delete", "/F", "/TN", f"{GROUP}\\{job['id']}")


def text(job):
    if not SCHEDULE:
        return KINDS[job["kind"]]
    where = f" at {job['time']}" + {"week": f", {DAYS[(int(job['day']) - 1) % 7]}", "month": f", day {job['day']}"}.get(job["every"], "")
    return f"{KINDS[job['kind']]}, {EVERY[job['every']]}" + ("" if job["every"] == "hour" else where)


# -- doing the work, without a window
class Run:
    def __init__(self, exe, job):
        self.exe, self.job, self.lines, self.problems, self.proc, self.values = exe, job, [], [], None, options.load(os.path.join(os.path.dirname(exe), "fotarka-open.exe"))

    def say(self, text, problem=False):
        self.lines.append(text)
        if problem:
            self.problems.append(text)

    def pack(self, *args, files=None):
        """Runs fka.exe and gives its lines."""
        name = None
        if files is not None:
            fd, name = tempfile.mkstemp(suffix=".txt", prefix="fotarka_")
            with open(fd, "w", encoding="utf-8", newline="\n") as f:
                f.writelines(f"{a}\t{b}\n" for a, b in files)
            args = (*args, "--list", name)
        # An open input that says nothing: closing it would stop the work.
        p = subprocess.Popen([self.exe, args[0], "--lines", "--low", "--threads", str(options.count(self.values["threads"])), *args[1:]],
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8", errors="replace", creationflags=HIDE)
        self.proc = p
        try:
            for line in p.stdout:
                yield line.rstrip("\n").split("\t")
            if p.wait() not in (0, 1):
                self.say(f"{system.FKA} stopped before it had finished (error {p.returncode & 0xffffffff:x}). What it had finished is complete, the rest is done next time", True)
        finally:
            self.stop()
            if name:
                options.gone(name)

    def stop(self):
        """Files that were begun are given up, nothing half done stays."""
        if self.proc and not self.proc.stdin.closed:
            options.hush(self.proc)

    def reachable(self):
        good = []
        for f in self.job["folders"]:
            if os.path.isdir(f):
                good.append(f)
            else:
                self.say(f"This folder can't be reached: {f}", True)
        return good

    def check(self):
        folders, good, mend = self.reachable(), 0, []
        if folders:
            for e in self.pack("check", *([] if self.job["full"] else ["--quick"]), *folders):
                if e[0] == "ok":
                    good += 1
                elif e[0] == "mend":
                    mend.append(e[1])
                    self.say(f"{e[1]}: {e[2]}", not self.job["repair"])
                elif e[0] == "fail":
                    self.say(f"{e[1]}: {e[2]}", True)
        fixed = 0
        if mend and self.job["repair"]:
            for e in self.pack("repair", files=[(p, p) for p in mend]):
                if e[0] == "ok":
                    fixed += 1
                elif e[0] == "look":
                    self.say(f"{e[1]}: {e[2]}", True)
                if e[0] == "ok":
                    self.say(f"{e[1]}: repaired completely.")
                elif e[0] in ("fail", "mend"):
                    self.say(f"{e[1]}: {e[2]}", True)
        return f"{good} file(s) are good" + (f", {fixed} repaired" if fixed else "")

    def compress(self):
        wanted, todo, packed = tuple(k for k in options.kinds(self.values) if k not in options.PACKED), [], []
        try:
            with open(KEPT, encoding="utf-8") as f:
                kept = set(f.read().split("\n"))
        except OSError:
            kept = set()
        out = self.job["out"]
        rest = options.copy_rest(self.values) if out else []
        for top in self.reachable():
            for folder, dirs, files in options.walk(top, onerror=lambda e: self.say(f"This folder can't be read: {e}", True)):
                dirs[:] = [d for d in dirs if d.lower() not in options.CACHE_NAMES and not (out and os.path.normcase(os.path.join(folder, d)) == os.path.normcase(out))]
                for f in files:
                    p = os.path.join(folder, f)
                    try:
                        p.encode()
                    except UnicodeEncodeError:
                        self.say(f"The name of this file contains an invalid character, so it was skipped: {p.encode(errors='replace').decode()}", True)
                        continue
                    place = os.path.join(os.path.basename(top) or top[:1], os.path.relpath(p, top))
                    if options.packed(f) and not out:
                        packed.append((p, place))
                    if not f.lower().endswith(wanted) or options.is_text(p):
                        continue
                    to = options.found(os.path.join(out, place) if out else p)
                    try:
                        s = os.stat(p)
                    except OSError:
                        continue
                    if out and to:
                        packed.append((to, place + to[-(5 if to.lower().endswith(".arwz") else 4):]))
                    # Files that were just written may still be growing. They get their turn next time.
                    if not to and s.st_size and time.time() - s.st_mtime > 120 and time.time() - s.st_ctime > 120 and (kept_line(p, s) not in kept or rest and not os.path.exists(os.path.join(out, place))):
                        todo.append((p, place))
        good = before = after = copied = 0
        if todo:
            places = dict(todo)
            for e in self.pack("pack", *options.pack_choices(self.values), *(["-o", out] if out else []), *rest, files=todo):
                if e[0] == "ok":
                    good, before, after = good + 1, before + int(e[2]), after + int(e[3])
                    packed.append((e[5], places[e[1]] + options.PACKED[0]))
                elif e[0] == "look":  # packed all the same, and said only once: it is not tried again
                    self.say(f"{e[1]}: this original looks damaged: {e[2]}", True)
                elif e[0] == "keep":
                    copied += len(e) == 4
                    try:
                        s = os.stat(e[1])
                        with open(KEPT, "a", encoding="utf-8") as f:
                            f.write(kept_line(e[1], s) + "\n")
                    except OSError:
                        pass  # it is gone, or the note can't be written: it is tried again next time
                elif e[0] == "fail":
                    self.say(f"{e[1]}: {e[2]}", True)
        text = f"{good} new file(s) compressed" + (f", {(before - after) / 1e6:.0f} MB less" if good else "") + (f", {copied} copied unchanged" if copied else "")
        if self.job["copy"]:
            if os.path.isdir(self.job["copy"]):
                text += f", {self.copy(packed)} copied"
            else:
                self.say(f"The folder for copies can't be reached: {self.job['copy']}", True)
        return text

    def copy(self, packed):
        """Copies packed files that are not there yet, and reads every copy again to compare it."""
        import backup  # which itself needs this file
        n = 0
        for p, place in dict(packed).items():
            to = os.path.join(self.job["copy"], place)
            to = options.found(options.plain(to)) or to  # a copy from before 1.0 is the same file with another name
            try:
                if not os.path.exists(p):
                    continue
                if os.path.exists(to):
                    # Repair data may have been added, or the photo packed again: the two are then not the same file.
                    if os.path.getsize(to) != os.path.getsize(p):
                        self.say(f"Another file with this name already exists, so this one was not copied: {to}", True)
                    continue
                backup.copy(p, to, threading.Event())  # read again from the disk itself, and compared, before it gets its name
                n += 1
            except OSError as e:
                self.say(f"Can't copy {p}: {e.strerror or e}", True)
        return n


def run(exe, ident):
    """One job. The result is kept as a report, and shown only if something is wrong."""
    job = next((j for j in load() if j["id"] == ident), None)
    if not job:
        return None
    r, began = Run(exe, job), datetime.datetime.now()
    try:
        result = r.check() if job["kind"] == "check" else r.compress()
    except Exception as e:
        result = "it could not finish"
        r.say(f"{type(e).__name__}: {e}", True)
    if r.problems:
        result += f", {len(r.problems)} problem(s)"
    stamp = began.strftime("%Y-%m-%d %H:%M")
    name = os.path.join(REPORTS, f"{began.strftime('%Y-%m-%d %H%M%S')} {job['kind']}.txt")
    try:
        options.write(name, "\n".join([f"{stamp}  {text(job)}", *job["folders"], "", f"Result: {result}", ""] + r.lines) + "\n")
        for o in sorted(os.listdir(REPORTS))[:-200]:
            options.gone(os.path.join(REPORTS, o))
        with options.alone("jobs"):
            jobs = load()  # it may have been changed while we worked
            for j in jobs:
                if j["id"] == ident:
                    j["last"], j["bad"], j["report"] = f"{stamp}: {result}", len(r.problems), name
            save(jobs)
    except OSError as e:  # the problems themselves are still shown
        r.say(f"The report can't be saved: {e.strerror or e}", True)
    return result, r.problems, name
