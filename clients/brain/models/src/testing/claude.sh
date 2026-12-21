printf '%s\n' "$$" >> "$seen/pids"
printf '%s\n' "$@" > "$seen/args"
event() { printf '%s\n' "$1"; }
start() { event '{"type":"system","subtype":"init","tools":[],"mcp_servers":[]}'; }
say() { event '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"'"$1"'"}}}'; }
stop() { event '{"type":"stream_event","event":{"type":"message_stop"}}'; }
result() { event '{"type":"result","is_error":false,"result":"all"}'; }
n=0
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$seen/messages"
  n=$((n + 1))
  TURN
done
