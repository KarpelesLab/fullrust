# Fake DNS server for the resolver harness. 127.0.0.1 = ns1, 127.0.0.2 = ns2,
# 127.0.0.3 = blackhole (drops everything). UDP and TCP on each.
import socket, struct, threading, sys, time
def name_at(b, p):
    labels = []
    while True:
        l = b[p]
        if l == 0: p += 1; break
        labels.append(b[p+1:p+1+l].decode()); p += 1 + l
    return ".".join(labels), p
def enc(n): return b"".join(bytes([len(x)]) + x.encode() for x in n.split(".")) + b"\0"
def rr(owner, t, rdata, cls=1):
    return enc(owner) + struct.pack(">HHIH", t, cls, 60, len(rdata)) + rdata
def A(o, ip, cls=1): return rr(o, 1, socket.inet_aton(ip), cls)
def AAAA(o, ip): return rr(o, 28, socket.inet_pton(socket.AF_INET6, ip))
def CNAME(o, t): return rr(o, 5, enc(t))
def answer(q, tcp, who):
    qid, fl, qd = struct.unpack(">HHH", q[:6]); raw, p = name_at(q, 12)
    qt, qc = struct.unpack(">HH", q[p:p+4]); qsec = q[12:p+4]; name = raw.lower()
    ans = []; rcode = 0; tc = 0; pre = []
    log(f"{who} q {raw} t{qt} tcp={tcp}")
    if who == "ns3": return None, pre
    if name == "short.svc.cluster.local":
        if qt == 1: ans = [A(raw, "10.0.0.7")]
    elif name == "short.localdomain" and qt == 1: ans = [A(raw, "10.0.0.8")]
    elif name == "only.localdomain" and qt == 1: ans = [A(raw, "10.0.0.9")]
    elif name == "big.test":
        if qt == 1:
            recs = [A(raw, f"10.1.{i//250}.{i%250+1}") for i in range(60)]
            if tcp: ans = recs
            else: ans = recs[:20]; tc = 1
    elif name == "v6only.test":
        if qt == 28: ans = [AAAA(raw, "2001:db8::1")]
    elif name == "both.test":
        ans = [A(raw, "10.6.6.6")] if qt == 1 else [AAAA(raw, "2001:db8::6")] if qt == 28 else []
    elif name == "cname.test":
        ans = [CNAME(raw, "mid.test"), CNAME("mid.test", "real.test"), A("evil.test", "6.6.6.6")]
        if qt == 1: ans += [A("real.test", "10.2.2.2"), A("real.test", "7.7.7.7", cls=3)]
    elif name in ("spoof.test", "spoofid.test", "spoofq.test", "spoofqr.test"):
        kinds = {"spoof.test": ["badid", "badq", "noqr"], "spoofid.test": ["badid"],
                 "spoofq.test": ["badq"], "spoofqr.test": ["noqr"]}[name]
        if qt == 1: ans = [A(raw, "10.3.3.3")]; pre = kinds
    elif name == "ns2only.test":
        if who == "ns1": return None, pre
        if qt == 1: ans = [A(raw, "10.4.4.4")]
    elif name == "sf1.test":
        if who == "ns1": rcode = 2
        elif qt == 1: ans = [A(raw, "10.5.5.5")]
    elif name == "mixed.test":
        qsec = enc(name) + q[p:p+4]  # echo the question lower-cased
        if qt == 1: ans = [A(raw, "10.7.7.7")]
    elif name == "nodata.test": pass
    elif name == "servfail.test": rcode = 2
    elif name == "refused.test": rcode = 5
    else: rcode = 3
    flags = 0x8180 | rcode | (tc << 9)
    r = struct.pack(">HHHHHH", qid, flags, 1, len(ans), 0, 0) + qsec + b"".join(ans)
    return r, pre
LOG = open(sys.argv[1], "a")
lock = threading.Lock()
def log(s):
    with lock: LOG.write(s + "\n"); LOG.flush()
def udp(ip, who):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind((ip, 53))
    while True:
        q, a = s.recvfrom(4096)
        r, pre = answer(q, False, who)
        if r is None: continue
        for kind in pre:
            bad = bytearray(r)
            if kind == "badid": bad[0] ^= 0xff; bad[1] ^= 0x5a
            if kind == "noqr": bad[2] &= 0x7f
            if kind == "badq":  # right ID, different question name
                bad[13] = ord("x")
            bad[-4:] = socket.inet_aton("6.6.6.6")
            s.sendto(bytes(bad), a)
        if pre: time.sleep(0.05)
        s.sendto(r, a)
def recvn(c, n):
    b = b""
    while len(b) < n:
        x = c.recv(n - len(b))
        if not x: raise EOFError
        b += x
    return b
def tcpconn(c, who):
    try:
        while True:
            l = struct.unpack(">H", recvn(c, 2))[0]
            r, _ = answer(recvn(c, l), True, who)
            if r is None: return
            c.sendall(struct.pack(">H", len(r)) + r)
    except (EOFError, OSError): pass
    finally: c.close()
def tcp(ip, who):
    s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind((ip, 53)); s.listen(8)
    while True:
        c, _ = s.accept()
        threading.Thread(target=tcpconn, args=(c, who), daemon=True).start()
for ip, who in (("127.0.0.1", "ns1"), ("127.0.0.2", "ns2"), ("127.0.0.3", "ns3")):
    threading.Thread(target=udp, args=(ip, who), daemon=True).start()
    threading.Thread(target=tcp, args=(ip, who), daemon=True).start()
while True: time.sleep(100)
