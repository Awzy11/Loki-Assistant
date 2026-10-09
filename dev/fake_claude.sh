#!/usr/bin/env bash
# Stand-in for the `claude` CLI in stream-json mode. Logs each prompt to $FAKE_CLAUDE_LOG.
# While $FAKE_CLAUDE_STATE/limit exists it reports a usage limit as an error `result`.
# If the prompt contains "use a tool" it also emits a tool_use / tool_result pair.
prompt=""; flags=""
while [ $# -gt 0 ]; do
  case "$1" in -p) prompt="$2"; shift;; --resume|--session-id) flags="$flags $1 $2"; shift;; esac
  shift
done
printf 'FLAGS:%s\n' "$flags" >> "${FAKE_CLAUDE_LOG:-/dev/null}"
printf '%s\n---END-PROMPT---\n' "$prompt" >> "${FAKE_CLAUDE_LOG:-/dev/null}"
# Behaviors key off the last line only: a handoff block may quote earlier user messages.
prompt=$(printf '%s' "$prompt" | tail -n1)
if [ -e "${FAKE_CLAUDE_STATE:-/nonexistent}/limit" ]; then
  echo '{"type":"result","is_error":true,"result":"Claude AI usage limit reached|1760000000"}'; exit 1
fi
case "$prompt" in *"use a tool"*)
  echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Read","input":{"file_path":"/x"}}]}}'
  echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1","content":"file body"}]}}';;
esac
case "$prompt" in *"be slow"*)
  echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"thinking slowly "}}}'
  sleep 60;;
esac
echo '{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.5,"resetsAt":1791508200}}}}'
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"claude "}}}'
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"answered"}}}'
echo '{"type":"result","is_error":false,"result":"claude answered"}'
