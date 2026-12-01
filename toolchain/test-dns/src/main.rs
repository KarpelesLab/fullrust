use std::net::ToSocketAddrs;
use std::time::Instant;
fn main() {
    for h in std::env::args().skip(1) {
        let t = Instant::now();
        let r = (h.as_str(), 80).to_socket_addrs();
        let el = t.elapsed().as_millis();
        match r {
            Ok(it) => {
                let v: Vec<String> = it.map(|a| a.ip().to_string()).collect();
                let n = v.len();
                let mut s = v.clone(); s.sort(); s.dedup();
                println!("{h}: OK n={n} uniq={} [{}] {}ms", s.len(), v.iter().take(4).cloned().collect::<Vec<_>>().join(","), el);
            }
            Err(e) => println!("{h}: ERR {:?} {} {}ms", e.kind(), e, el),
        }
    }
}
