#!/usr/bin/env bash
# Two devices on a private virtual network: discovery, the number check,
# speed, and recovery when the link dies mid-transfer. Linux, needs root.
#   cargo build --release -p hop-cli && sudo scripts/lan-test.sh
set -euo pipefail
hop=$(realpath "$(dirname "$0")/../target/release/hop")
work=$(mktemp -d)
a=hopa$$ b=hopb$$
receiver=
cleanup() {
  [ -n "$receiver" ] && kill "$receiver" 2>/dev/null || true
  ip netns del $a 2>/dev/null || true
  ip netns del $b 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT
fail() { echo "FAIL: $1"; cat "$work"/*.txt; exit 1; }

ip netns add $a; ip netns add $b
ip -n $a link add eth0 type veth peer name eth0 netns $b
ip -n $a addr add 10.77.0.1/24 dev eth0; ip -n $b addr add 10.77.0.2/24 dev eth0
for n in $a $b; do
  ip -n $n link set lo up; ip -n $n link set eth0 up; ip -n $n route add default dev eth0
done

mkdir "$work/in"
ip netns exec $b "$hop" --lan-only --data-dir "$work/b" --name "Test phone" receive --yes --into "$work/in" >"$work/receive.txt" 2>&1 &
receiver=$!
send() { ip netns exec $a "$hop" --lan-only --data-dir "$work/a" --name "Test laptop" send --to "test phone" "$@"; }

echo y | send --text "hello there" >"$work/send1.txt" 2>&1 || fail "text to a discovered device"
number=$(grep -oE '[0-9]{3} [0-9]{3}' "$work/send1.txt")
grep -q "Number: $number" "$work/receive.txt" || fail "both sides must show the same number"
grep -q "hello there" "$work/receive.txt" || fail "text did not arrive"
echo "ok  found by name, same number on both sides, text arrived"

if echo n | send --text "secret plans" >"$work/send2.txt" 2>&1; then fail "a refused number must stop the send"; fi
grep -q "secret plans" "$work/receive.txt" && fail "content was sent without confirmation"
echo "ok  nothing is sent when the numbers don't match"

# A router that keeps multicast and broadcast from its Wi-Fi devices, and a
# firewall on the receiver that lets in nothing it didn't ask for.
for n in $a $b; do
  ip netns exec $n iptables -A INPUT -d 224.0.0.0/4 -j DROP
  ip netns exec $n iptables -A INPUT -d 10.77.0.255 -j DROP
  ip netns exec $n ip6tables -A INPUT -p udp -d ff00::/8 -j DROP
done
send --yes --text "past the router" >"$work/send6.txt" 2>&1 || fail "discovery without multicast"
grep -q "past the router" "$work/receive.txt" || fail "text without multicast"
echo "ok  found where the router filters multicast"
ip netns exec $b iptables -A INPUT -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
ip netns exec $b iptables -P INPUT DROP
ip netns exec $b ip6tables -P INPUT DROP
sleep 12 # Until the receiver has asked around again.
send --yes --text "past the firewall" >"$work/send7.txt" 2>&1 || fail "reaching a device behind a firewall"
grep -q "past the firewall" "$work/receive.txt" || fail "text through a firewall"
echo "ok  found and reached behind a firewall as well"
for n in $a $b; do for t in iptables ip6tables; do ip netns exec $n $t -P INPUT ACCEPT; ip netns exec $n $t -F INPUT; done; done

# Move both devices to another network: discovery has to follow.
ip -n $a addr del 10.77.0.1/24 dev eth0; ip -n $b addr del 10.77.0.2/24 dev eth0
ip -n $a addr add 10.78.0.1/24 dev eth0; ip -n $b addr add 10.78.0.2/24 dev eth0
for n in $a $b; do ip -n $n route replace default dev eth0; done
sleep 4
send --yes --text "after moving" >"$work/send5.txt" 2>&1 || fail "discovery after a network change"
grep -q "after moving" "$work/receive.txt" || fail "text after a network change"
echo "ok  still found after switching networks"

head -c 1000000000 /dev/urandom >"$work/big.bin"
send --yes "$work/big.bin" >"$work/send3.txt" 2>&1 || fail "1 GB transfer"
cmp "$work/big.bin" "$work/in/big.bin" || fail "1 GB differs"
echo "ok  1 GB, no link limit: $(grep Done "$work/send3.txt")"

# The link dies for 25 seconds, longer than the idle timeout, once the
# transfer is well under way.
for i in 1 2 3; do cat "$work/big.bin"; done >"$work/bigger.bin"
send --yes "$work/bigger.bin" >"$work/send4.txt" 2>&1 &
sender=$!
until [ "$(du -sm "$work/in/.hop-partial" 2>/dev/null | cut -f1)" -gt 300 ] 2>/dev/null; do
  kill -0 $sender 2>/dev/null || fail "3 GB transfer ended too early"
  sleep 0.05
done
ip -n $a link set eth0 down; sleep 25; ip -n $a link set eth0 up; ip -n $a route replace default dev eth0
wait $sender || fail "recovery after a dead link"
grep -q reconnecting "$work/send4.txt" || fail "the link was meant to drop"
cmp "$work/bigger.bin" "$work/in/bigger.bin" || fail "resumed file differs"
echo "ok  25 s outage during 3 GB: $(grep -c reconnecting "$work/send4.txt") reconnect tries, file intact, $(grep Done "$work/send4.txt")"
