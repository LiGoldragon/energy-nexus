#!/bin/sh
test "$1" = app-server || exit 1
read -r initialize && read -r initialized && read -r request || exit 1
printf '{"jsonrpc":"2.0","id":2,"result":{"ok":true,"pid":%s}}\n' "$$"
# Keep the answering PID alive without leaving a descendant behind.
exec sleep 60
