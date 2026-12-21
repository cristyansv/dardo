printf '%s\n' "$$" >> "$seen/pids"
printf '%s\n' "$@" > "$seen/args"
event() { printf '%s\n' "$1"; }
start() { event '{"type":"system","subtype":"init","tools":[],"mcp_servers":[]}'; }
say() { event '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"'"$1"'"}}}'; }
stop() { event '{"type":"stream_event","event":{"type":"message_stop"}}'; }
result() { event '{"type":"result","is_error":false,"result":"all"}'; }
fail() { event '{"type":"result","is_error":true,'"$1"'}'; }
hear() { IFS= read -r line && printf '%s\n' "$line" >> "$seen/messages"; }
heard() { event '{"type":"control_response","response":{"subtype":"success"}}'; }
interrupted() { hear; heard; stop; event '{"type":"user"}'; fail '"subtype":"error_during_execution"'; }
wait_for() { for _ in $(seq 3000); do [ -e "$seen/$1" ] && return; sleep 0.01; done; }
n=0
while hear; do
  case "$line" in *control_request*) heard; continue ;; esac
  n=$((n + 1))
  TURN
done
