"""A phone for the tests: what the app does, in Python."""
import base64, hashlib, json, os, queue, socket, ssl, struct, threading, urllib.parse
import phone


def sha(b):
    return hashlib.sha256(b).hexdigest()


class Lost(Exception):
    pass


class Phone:
    def __init__(self, link, name="Test iPhone", device="d1", key=None, host="127.0.0.1", hello=True):
        q = dict(urllib.parse.parse_qsl(link.split("?", 1)[1]))
        self.name, self.device, self.key, self.q = name, device, key, q
        self.raw = socket.create_connection((host, int(q["p"])), 10)
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        c.check_hostname, c.verify_mode = False, ssl.CERT_NONE
        self.sock = phone.Secure(self.raw, c, False)
        self.raw.settimeout(120)
        seen = base64.urlsafe_b64encode(hashlib.sha256(self.sock.tls.getpeercert(True)).digest()).decode().rstrip("=")
        assert seen == q["f"], "another computer"
        self.n, self.waiting, self.lock = 0, {}, threading.Lock()
        threading.Thread(target=self.listen, daemon=True).start()
        if hello:
            self.hi = self.ask(do="hello", version=1, device=device, name=name, **(dict(key=key) if key else dict(code=q["c"])))
            self.key = self.hi.get("key", key)

    def exactly(self, n):
        b = bytearray(n)
        at = 0
        while at < n:
            k = self.sock.recv_into(memoryview(b)[at:])
            if not k:
                raise ConnectionError
            at += k
        return bytes(b)

    def listen(self):
        try:
            while True:
                a, b = struct.unpack(">II", self.exactly(8))
                m = json.loads(self.exactly(a))
                self.exactly(b)
                with self.lock:
                    q = self.waiting.pop(m["n"])
                q.put(m)
        except (OSError, ValueError, KeyError):
            with self.lock:
                for q in self.waiting.values():
                    q.put(None)
                self.waiting = None

    def send(self, data=b"", **m):
        q = queue.Queue()
        with self.lock:
            self.n += 1
            if self.waiting is None:
                raise Lost
            self.waiting[self.n] = q
            b = json.dumps(dict(m, n=self.n)).encode()
            try:
                self.sock.sendall(struct.pack(">II", len(b), len(data)) + b + data)
            except OSError:
                raise Lost from None
        return q

    def ask(self, data=b"", **m):
        r = self.send(data, **m).get(timeout=120)
        if r is None:
            raise Lost
        return r

    def begin(self, data, name, packed=None, **more):
        """`packed`: what is sent instead of the original."""
        s = packed if packed is not None else data
        return self.ask(do="begin", name=name, size=len(data), sha=sha(data), bytes=len(s), packed=packed is not None, sum=sha(s), **more)

    def give(self, data, name, packed=None, step=1 << 20, stop=None, **more):
        b, s = self.begin(data, name, packed, **more), packed if packed is not None else data
        if not b["ok"]:
            return b
        for at in range(b["at"], len(s), step):
            if stop is not None and at >= stop:
                self.close()
                return None
            self.send(s[at:at + step], do="data", id=b["id"], at=at)
        return dict(self.ask(do="end", id=b["id"]), began=b["at"])

    def close(self):
        try:
            self.raw.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.raw.close()
