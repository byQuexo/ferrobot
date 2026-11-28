# Run by the daemon in a helper sharing an agent computer's network: "on" blocks this computer's
# host and the private networks except the daemon (host and port) and the DNS servers; "off" lets
# everything through. The chain is replaced in one step, so a re-apply leaves no gap.
set -eu
mode=$1 host=$2 port=$3
for family in 4 6; do
  if [ $family = 4 ]; then t=iptables; hosts=ahostsv4; nets="10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 100.64.0.0/10"
  else t=ip6tables; hosts=ahostsv6; nets="fc00::/7 fe80::/10"; fi
  {
    echo '*filter'
    echo ':FERROBOT - [0:0]'
    if [ "$mode" = on ]; then
      echo '-A FERROBOT -o lo -j RETURN'
      for ip in $(getent $hosts "$host" | awk '{print $1}' | sort -u); do
        echo "-A FERROBOT -d $ip -p tcp --dport $port -j RETURN"
        echo "-A FERROBOT -d $ip -j REJECT"
      done
      for ns in $(awk '/^nameserver/ {print $2}' /etc/resolv.conf); do
        case $ns in *:*) [ $family = 6 ] || continue ;; *) [ $family = 4 ] || continue ;; esac
        echo "-A FERROBOT -d $ns -p udp --dport 53 -j RETURN"
        echo "-A FERROBOT -d $ns -p tcp --dport 53 -j RETURN"
      done
      for n in $nets; do echo "-A FERROBOT -d $n -j REJECT"; done
    fi
    echo 'COMMIT'
  } | $t-restore --noflush
  $t -C OUTPUT -j FERROBOT 2>/dev/null || $t -I OUTPUT 1 -j FERROBOT
done
