#!/bin/sh
# A stand-in for Claude Code in the tests. Each test writes its own copy with the three values
# below filled in, because the environment this runs in is cleared.
MODE='@MODE@'
RECORD='@RECORD@'
VERSION='@VERSION@'

if [ "$1" = "--version" ]; then
    echo "$VERSION (Claude Code)"
    exit 0
fi

echo start >>"$RECORD/starts"
ls -A | wc -l >"$RECORD/cwd-entries"
pwd >"$RECORD/cwd"
env >"$RECORD/env"
printf '%s\0' "$@" >"$RECORD/argv"

session=
previous=
for argument; do
    [ "$previous" = "--session-id" ] && session=$argument
    previous=$argument
done

respond() {
    printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$1"
}
event() {
    printf '%s\n' "$1"
}

while IFS= read -r line; do
    printf '%s\n' "$line" >>"$RECORD/stdin"
    id=${line#*'"request_id":"'}
    id=${id%%'"'*}
    case $line in
    *'"subtype":"initialize"'*)
        account='{"apiProvider":"firstParty","subscriptionType":"max","email":"someone@example.invalid"}'
        case $MODE in
        signed-out) account='{"apiProvider":"firstParty","tokenSource":"none"}' ;;
        api-key) account='{"apiProvider":"firstParty","apiKeySource":"ANTHROPIC_API_KEY"}' ;;
        other-provider) account='{"apiProvider":"bedrock"}' ;;
        esac
        case $MODE in
        malformed) respond '{}' ;;
        garbage) echo 'not a message' ;;
        control-request) event '{"type":"control_request","request_id":"9","request":{"subtype":"can_use_tool"}}' ;;
        *) respond "{\"account\":$account}" ;;
        esac
        ;;
    *'"subtype":"get_usage"'*)
        available=true
        five=12
        extra='{"is_enabled":false,"credits_can_pay":"no"}'
        spend=false
        case $MODE in
        extra-usage) extra='{"is_enabled":true}' ;;
        no-extra-field) extra='{}' ;;
        credits) extra='{"is_enabled":false,"credits_can_pay":"yes"}' ;;
        spend) spend=true ;;
        quota) five=100 ;;
        no-limits) available=false ;;
        esac
        respond "{\"rate_limits_available\":$available,\"rate_limits\":{\"five_hour\":{\"utilization\":$five,\"resets_at\":\"2001-02-03T04:05:06.5+00:00\"},\"seven_day\":{\"utilization\":34,\"resets_at\":null},\"extra_usage\":$extra,\"spend\":{\"enabled\":$spend}}}"
        ;;
    *'"subtype":"get_context_usage"'*)
        memory='[]'
        mcp='[]'
        [ "$MODE" = memory ] && memory='[{"path":"CLAUDE.md"}]'
        [ "$MODE" = mcp ] && mcp='[{"name":"mcp__other__tool"}]'
        respond "{\"memoryFiles\":$memory,\"mcpTools\":$mcp}"
        ;;
    *'"type":"user"'*)
        mkdir -p "$HOME/.claude/projects/fake/$session"
        : >"$HOME/.claude/projects/fake/$session.jsonl"
        tools='[]'
        [ "$MODE" = init-tool ] && tools='["Read"]'
        plugins='[{"source":"agents@builtin"}]'
        [ "$MODE" = plugin ] && plugins='[{"source":"other@market"}]'
        event "{\"type\":\"system\",\"subtype\":\"init\",\"tools\":$tools,\"mcp_servers\":[],\"skills\":[],\"slash_commands\":[],\"agents\":[\"Explore\"],\"plugins\":$plugins,\"apiKeySource\":\"none\",\"permissionMode\":\"dontAsk\",\"model\":\"claude-test\"}"
        event '{"type":"something_new"}'
        case $MODE in
        tool-use)
            event '{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"Read"}}}'
            sleep 30
            ;;
        overage)
            event '{"type":"rate_limit_event","rate_limit_info":{"isUsingOverage":true}}'
            sleep 30
            ;;
        hang)
            sh -c 'trap "" TERM; sleep 30' &
            echo $! >"$RECORD/grandchild"
            wait
            ;;
        esac
        if [ -f "$RECORD/reply" ]; then
            cat "$RECORD/reply"
        else
            event '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"{\"issues\":[]}"}}}'
        fi
        failed=false
        [ "$MODE" = error ] && failed=true
        event "{\"type\":\"result\",\"is_error\":$failed,\"terminal_reason\":\"completed\",\"total_cost_usd\":1,\"usage\":{\"input_tokens\":2,\"cache_creation_input_tokens\":30,\"cache_read_input_tokens\":100,\"output_tokens\":7}}"
        ;;
    esac
done
