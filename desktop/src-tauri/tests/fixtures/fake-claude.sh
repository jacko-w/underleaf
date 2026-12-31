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

if [ "$1" = auth ]; then
    printf '%s ' "$@" >>"$RECORD/auth"
    env >"$RECORD/auth-env"
    case $MODE in
    login-fails) exit 1 ;;
    login-hang)
        sh -c 'trap "" TERM; sleep 30' &
        echo $! >"$RECORD/grandchild"
        wait
        ;;
    esac
    exit 0
fi

echo start >>"$RECORD/starts"
echo $$ >"$RECORD/pid"
ls -A | wc -l >"$RECORD/cwd-entries"
pwd >"$RECORD/cwd"
env >"$RECORD/env"
printf '%s\0' "$@" >"$RECORD/argv"

session=
tooled=
previous=
for argument; do
    [ "$previous" = "--session-id" ] && session=$argument
    [ "$argument" = "--allowedTools" ] && tooled=1
    previous=$argument
done

respond() {
    printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$1"
}
event() {
    printf '%s\n' "$1"
}

# A research conversation: what the one tool server must look like.
server='{"name":"underleaf","status":"connected","source":"sdk"}'
listed='{"name":"mcp__underleaf__list_files","serverName":"underleaf"},{"name":"mcp__underleaf__read_file","serverName":"underleaf"},{"name":"mcp__underleaf__read_section","serverName":"underleaf"},{"name":"mcp__underleaf__search_files","serverName":"underleaf"}'
tool_names='["mcp__underleaf__list_files","mcp__underleaf__read_file","mcp__underleaf__read_section","mcp__underleaf__search_files"]'
asked=0
contexts=0
turned=

# Sends one JSON-RPC message as Claude Code does and records the reply.
mcp() {
    asked=$((asked + 1))
    name=underleaf
    [ "$MODE" = other-server-message ] && name=other
    event "{\"type\":\"control_request\",\"request_id\":\"m$asked\",\"request\":{\"subtype\":\"mcp_message\",\"server_name\":\"$name\",\"message\":$1}}"
    IFS= read -r answer || exit 0
    printf '%s\n' "$answer" >>"$RECORD/answers"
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
        if [ -n "$tooled" ]; then
            mcp '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}'
            mcp '{"jsonrpc":"2.0","method":"notifications/initialized"}'
        fi
        case $MODE in
        malformed) respond '{}' ;;
        garbage) echo 'not a message' ;;
        control-request) event '{"type":"control_request","request_id":"9","request":{"subtype":"can_use_tool"}}' ;;
        *)
            efforts='"supportsEffort":true,"supportedEffortLevels":["low","medium","high","xhigh","max","ultra"]'
            models="{\"value\":\"default\",\"displayName\":\"Default\",$efforts},{\"value\":\"sonnet\",\"displayName\":\"Sonnet\",$efforts},{\"value\":\"opus\",\"displayName\":\"Opus\",$efforts},{\"value\":\"haiku\",\"displayName\":\"Haiku\"}"
            respond "{\"account\":$account,\"models\":[$models]}"
            ;;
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
        if [ -n "$tooled" ] && [ "$contexts" = 0 ]; then
            mcp '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
            mcp '{"jsonrpc":"2.0","id":2,"method":"resources/list"}'
        fi
        [ -f "$RECORD/quota" ] && five=100
        [ -f "$RECORD/extra-on" ] && extra='{"is_enabled":true}'
        # Holds up a process without tools, such as the check before a follow-up.
        if [ -z "$tooled" ] && [ -f "$RECORD/stall" ]; then
            echo $$ >"$RECORD/stalled"
            sleep 30
        fi
        # Like the real one, a process that has had a turn no longer says whether extra usage is on.
        if [ -n "$turned" ]; then
            respond '{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":1},"seven_day":{"utilization":1}}}'
            continue
        fi
        respond "{\"rate_limits_available\":$available,\"rate_limits\":{\"five_hour\":{\"utilization\":$five,\"resets_at\":\"2001-02-03T04:05:06.5+00:00\"},\"seven_day\":{\"utilization\":34,\"resets_at\":null},\"extra_usage\":$extra,\"spend\":{\"enabled\":$spend}}}"
        ;;
    *'"subtype":"get_context_usage"'*)
        memory='[]'
        mcp='[]'
        [ "$MODE" = memory ] && memory='[{"path":"CLAUDE.md"}]'
        [ "$MODE" = mcp ] && mcp='[{"name":"mcp__other__tool"}]'
        if [ -n "$tooled" ]; then
            # Like the real one, the first answer can come before the tools are listed.
            mcp='[]'
            [ "$contexts" -gt 0 ] && mcp="[$listed]"
            contexts=$((contexts + 1))
            [ "$MODE" = fifth-tool ] && mcp="[$listed,{\"name\":\"mcp__underleaf__write_file\",\"serverName\":\"underleaf\"}]"
            [ "$MODE" = other-tool ] && mcp="[{\"name\":\"mcp__underleaf__read_file\",\"serverName\":\"other\"}]"
            [ "$MODE" = never-listed ] && mcp='[]'
        fi
        respond "{\"memoryFiles\":$memory,\"mcpTools\":$mcp}"
        ;;
    *'"subtype":"mcp_status"'*)
        servers="{\"name\":\"underleaf\",\"status\":\"connected\",\"source\":\"sdk\",\"tools\":[{\"name\":\"read_section\"},{\"name\":\"list_files\"},{\"name\":\"search_files\"},{\"name\":\"read_file\"}]}"
        [ "$MODE" = second-server ] && servers="$servers,{\"name\":\"other\",\"status\":\"connected\",\"source\":\"user\",\"tools\":[]}"
        [ "$MODE" = not-sdk ] && servers='{"name":"underleaf","status":"connected","source":"user","tools":[]}'
        respond "{\"mcpServers\":[$servers]}"
        ;;
    *'"type":"user"'*)
        turned=1
        echo $$ >>"$RECORD/turns"
        mkdir -p "$HOME/.claude/projects/fake/$session"
        : >"$HOME/.claude/projects/fake/$session.jsonl"
        tools='[]'
        [ "$MODE" = init-tool ] && tools='["Read"]'
        plugins='[{"source":"agents@builtin"}]'
        [ "$MODE" = plugin ] && plugins='[{"source":"other@market"}]'
        servers='[]'
        if [ -n "$tooled" ]; then
            tools=$tool_names
            servers="[$server]"
            [ "$MODE" = fifth-init ] && tools="${tool_names%]},\"Read\"]"
            [ "$MODE" = second-init-server ] && servers="[$server,{\"name\":\"other\",\"status\":\"connected\",\"source\":\"user\"}]"
        fi
        event "{\"type\":\"system\",\"subtype\":\"init\",\"tools\":$tools,\"mcp_servers\":$servers,\"skills\":[],\"slash_commands\":[],\"agents\":[\"Explore\"],\"plugins\":$plugins,\"apiKeySource\":\"none\",\"permissionMode\":\"dontAsk\",\"model\":\"claude-test\"}"
        event '{"type":"something_new"}'
        if [ -n "$tooled" ]; then
            if [ -f "$RECORD/gate" ]; then
                echo waiting >"$RECORD/waiting"
                while [ ! -f "$RECORD/go" ]; do sleep 0.05; done
            fi
            if [ -f "$RECORD/calls" ]; then
                while IFS= read -r call <&3; do
                    event "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"name\":\"mcp__underleaf__read_file\"}]}}"
                    mcp "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":$call}"
                done 3<"$RECORD/calls"
            fi
            [ "$MODE" = unknown-control ] && event '{"type":"control_request","request_id":"9","request":{"subtype":"can_use_tool"}}'
            if [ -f "$RECORD/interruptible" ]; then
                event '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Partial"}}}'
                echo waiting >"$RECORD/waiting"
                IFS= read -r line || exit 0
                printf '%s\n' "$line" >>"$RECORD/stdin"
                if [ -f "$RECORD/deaf" ]; then
                    sleep 30 &
                    echo $! >"$RECORD/grandchild"
                    wait
                fi
                id=${line#*'"request_id":"'}
                id=${id%%'"'*}
                respond '{}'
                event '{"type":"result","is_error":true,"terminal_reason":"aborted_streaming","usage":{}}'
                continue
            fi
        fi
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
