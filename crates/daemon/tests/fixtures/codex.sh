#!/bin/sh
log="$0.log"
case "$1" in
    log-path) printf '%s' "$log"; exit ;;
    app-server) ;;
    *) exit 1 ;;
esac
read -r initialize && read -r initialized && read -r request || exit 1
if [ -e "$log" ]; then used=97; else used=8; fi
printf 'read\n' >> "$log"
resets=$(( $(date +%s) + 3600 ))
printf '{"jsonrpc":"2.0","id":2,"result":{"rateLimits":{"primary":{"usedPercent":%s,"resetsAt":%s,"windowDurationMins":300}}}}\n' "$used" "$resets"
