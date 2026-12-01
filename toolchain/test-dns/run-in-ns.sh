#!/bin/bash
# usage: RESOLV=file run-in-ns.sh binary hosts...   (run under unshare -rmn)
D=$(dirname $(readlink -f $0))
ip link set lo up
ip addr add 127.0.0.2/8 dev lo 2>/dev/null
ip addr add 127.0.0.3/8 dev lo 2>/dev/null
mount --bind ${RESOLV:-$D/resolv.conf} /etc/resolv.conf
: > $D/dns.log
python3 -I $D/fakedns.py $D/dns.log & P=$!
sleep 0.5
"$@"
kill $P
