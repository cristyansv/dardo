printf '%s\n' "$*" >> "$seen/runs"
features='shell_tool stable true
plugins stable true
web_search_request stable true
fast_mode stable true'
servers='[{"name":"demo-server","enabled":true},{"name":"already_off","enabled":false}]'
login='Logged in using ChatGPT'
hello='{"result":{}}'
account='{"type":"chatgpt","planType":"plus"}'
page='{"result":{"data":[{"name":"demo-server","tools":{}}],"nextCursor":"p2"}}'
last_page='{"result":{"data":[{"name":"already_off","tools":{}}],"nextCursor":null}}'
[ -f "$seen/settings" ] && . "$seen/settings"
case "$*" in
  *'features list') printf '%s\n' "$features"; exit "${features_fail:-0}" ;;
  *'mcp list --json') printf '%s\n' "$servers"; exit "${servers_fail:-0}" ;;
  'login status') printf '%s\n' "$login"; exit "${login_fail:-0}" ;;
esac
printf '%s\n' "$$" >> "$seen/pids"
hear() { IFS= read -r line && printf '%s\n' "$line" >> "$seen/messages"; }
answer() { printf '%s\n' "{\"id\":$id,${1#?}"; }
note() { printf '%s\n' "{\"method\":\"$1\",\"params\":{\"threadId\":\"$thread\",${2#?}}"; }
ask() { printf '%s\n' "{\"id\":$1,\"method\":\"$2\",\"params\":{\"threadId\":\"$thread\",${3#?}}"; }
lines() { ask "$1" item/tool/call "{\"callId\":\"$2\",\"tool\":\"freefall_commands\",\"arguments\":{\"lines\":$3}}"; hear; }
wait_for() { for _ in $(seq 3000); do [ -e "$seen/$1" ] && return; sleep 0.01; done; }
chat() { note item/agentMessage/delta "{\"delta\":\"$1\"}"; }
finish() { note turn/completed '{"turn":{"id":"U","status":"completed"}}'; }
threads=0
while hear; do
  id=${line#*\"id\":}
  id=${id%%[,\}]*}
  case "$line" in
    *'"method":"initialize"'*) answer "$hello" ;;
    *'"method":"account/read"'*) answer "{\"result\":{\"account\":$account}}" ;;
    *'"method":"mcpServerStatus/list"'*'"cursor"'*) answer "$last_page" ;;
    *'"method":"mcpServerStatus/list"'*) answer "$page" ;;
    *'"method":"thread/start"'*)
      threads=$((threads + 1))
      answer "{\"result\":{\"thread\":{\"id\":\"thr_$threads\"}}}"
      ;;
    *'"method":"turn/start"'*)
      thread=${line#*\"threadId\":\"}
      thread=${thread%%\"*}
      answer '{"result":{"turn":{"id":"U"}}}'
      TURN
      ;;
  esac
done
echo "$$" >> "$seen/ended"
