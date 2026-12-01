#!/bin/bash
# usage: cases.sh BINARY  -> runs every harness case in a fresh netns per resolv.conf
H=$(dirname $(readlink -f $0))
B=$1
run() { local conf=$1; shift; echo "## resolv=$conf"; RESOLV=$H/$conf unshare -rmn $H/run-in-ns.sh $B "$@" 2>&1; }
run resolv.conf short SHORT only redis short. big.test cname.test spoof.test spoofid.test spoofq.test spoofqr.test both.test v6only.test nodata.test nx.test sf1.test servfail.test refused.test ns2only.test mixed.TEST a..b "$(printf 'x%.0s' {1..64}).test" localhost
run resolv-refused.conf short both.test
run resolv-blackhole.conf short
run resolv-blackhole-t1.conf both.test
run resolv-dead.conf both.test
run resolv-domain.conf short only.localdomain
run resolv-none.conf both.test
