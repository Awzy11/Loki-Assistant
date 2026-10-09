#!/usr/bin/env bash
# Stand-in for the `claude` CLI. Logs each invocation's prompt to $FAKE_CLAUDE_LOG.
# While $FAKE_CLAUDE_STATE/limit exists, behaves like a subscription limit (stdout notice, exit 1).
prompt=""; while [ $# -gt 0 ]; do [ "$1" = "-p" ] && { prompt="$2"; shift; }; shift; done
printf '%s\n---END-PROMPT---\n' "$prompt" >> "${FAKE_CLAUDE_LOG:-/dev/null}"
if [ -e "${FAKE_CLAUDE_STATE:-/nonexistent}/limit" ]; then
  echo "Claude AI usage limit reached|1760000000"; exit 1
fi
echo "claude answered"
