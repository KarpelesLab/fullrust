# test-dns (manual)

Checks std's libc-free DNS resolver (`sys/net/connection/fullrust.rs`) against
glibc with a fake DNS server: search domains, `ndots`, `domain`, multiple
nameservers and `timeout`/`attempts`, refused and silent servers, spoofed
replies (wrong ID, question or QR bit), truncation → TCP, NXDOMAIN / NODATA /
SERVFAIL / REFUSED, CNAME chains, A+AAAA, invalid names.

It needs a private network and `/etc/resolv.conf` (`unshare -rmn`, `ip`,
`python3`), so it is not part of `run-tests.sh`. To run:

```console
cargo +fullrust-1.100 build --release --target x86_64-unknown-linux-fullrust
./cases.sh target/x86_64-unknown-linux-fullrust/release/dnst > out.txt
cargo build --release --target x86_64-unknown-linux-gnu      # reference
./cases.sh target/x86_64-unknown-linux-gnu/release/dnst > gnu.txt
diff gnu.txt out.txt
```

`expected-glibc.txt` is the glibc output. Expected differences: fullrust lists
IPv4 before IPv6 (glibc sorts per RFC 6724), rejects a reply without the QR bit
and a record of the wrong class (glibc accepts both), and reports invalid names
as `InvalidInput`.
