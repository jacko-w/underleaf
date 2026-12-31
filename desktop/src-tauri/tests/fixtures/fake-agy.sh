#!/bin/sh
# A stand-in for Antigravity in the tests. Each test writes its own copy with the three values
# below filled in, because the environment this runs in is cleared.
MODE='@MODE@'
RECORD='@RECORD@'
VERSION='@VERSION@'

case $1 in
--version)
    echo "$VERSION"
    exit 0
    ;;
usage)
    env >"$RECORD/env-usage"
    [ "$MODE" = usage-fails ] && exit 1
    if [ -f "$RECORD/usage" ]; then
        cat "$RECORD/usage"
    else
        printf 'Gemini Models\tWeekly Limit Remaining\t40%%\t2027-01-04T12:00:00Z\n'
        printf 'Gemini Models\tFive Hour Limit Remaining\tdisabled\t\n'
        printf 'Claude and GPT models\tWeekly Limit Remaining\t60%%\t2027-01-06T12:00:00Z\n'
        printf 'Claude and GPT models\tFive Hour Limit Remaining\t98%%\t2026-12-31T06:00:00Z\n'
    fi
    exit 0
    ;;
login | logout)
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
    ;;
esac

echo start >>"$RECORD/starts"
echo $$ >"$RECORD/pid"
pwd >"$RECORD/cwd"
env >"$RECORD/env"
printf '%s\0' "$@" >"$RECORD/argv"
log=
gemini=
previous=
for argument; do
    [ "$previous" = "--log-file" ] && log=$argument
    [ "$previous" = "--gemini-dir" ] && gemini=$argument
    previous=$argument
done
cat "$gemini/antigravity-cli/settings.json" >"$RECORD/settings"
cat "$gemini/config/agents/underleaf/agent.md" >"$RECORD/agent"

respond() {
    printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$1"
}
update() {
    printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"session-1","update":%s}}\n' "$1"
}
model=gemini-4-test
effort=high
options() {
    printf '"configOptions":[{"id":"model","currentValue":"%s","options":[{"value":"gemini-4-test"},{"value":"claude-test-5"},{"value":"gemini-orchestrator"},{"value":"llama-1"}]},{"id":"thought_level","currentValue":"%s","options":[]}]' "$model" "$effort"
}

while IFS= read -r line; do
    printf '%s\n' "$line" >>"$RECORD/stdin"
    id=${line#*'"id":'}
    id=${id%%[,\}]*}
    case $line in
    *'"method":"initialize"'*)
        respond '{"protocolVersion":1,"authMethods":[{"id":"oauth-personal"}]}'
        ;;
    *'"method":"authenticate"'*)
        tier=g1-pro-tier
        [ "$MODE" = free-tier ] && tier=free-tier
        if [ "$MODE" = signed-out ]; then
            printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"no"}}\n' "$id"
        else
            respond "{\"_meta\":{\"antigravity\":{\"tier\":{\"id\":\"$tier\",\"name\":\"Test plan\"}}}}"
        fi
        ;;
    *'"method":"session/new"'*)
        case $MODE in
        no-agent)
            echo 'W Agent "underleaf" not found, falling back to default' >>"$log"
            echo 'I Creating new cascade trajectory (agentScript=false)' >>"$log"
            ;;
        silent-log) ;;
        *) echo 'I Creating new cascade trajectory (agentScript=true)' >>"$log" ;;
        esac
        listed='{"modelId":"gemini-4-test-high","name":"Gemini Test (High)"},{"modelId":"gemini-4-test-low","name":"Gemini Test (Low)"},{"modelId":"claude-test-5-medium","name":"Claude Test (Medium)"},{"modelId":"gemini-orchestrator","name":"Orchestrator"},{"modelId":"llama-1-low","name":"Llama (Low)"}'
        respond "{\"sessionId\":\"session-1\",$(options),\"models\":{\"availableModels\":[$listed]}}"
        ;;
    *'"method":"session/set_config_option"'*)
        option=${line#*'"configId":"'}
        option=${option%%'"'*}
        value=${line#*'"value":"'}
        value=${value%%'"'*}
        case $option in
        model) [ "$MODE" = keeps-model ] || model=$value ;;
        *) effort=$value ;;
        esac
        update "{\"sessionUpdate\":\"config_option_update\",$(options)}"
        respond "{$(options)}"
        ;;
    *'"method":"session/prompt"'*)
        echo $$ >>"$RECORD/turns"
        update '{"sessionUpdate":"available_commands_update","availableCommands":[]}'
        update '{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Thinking"}}'
        case $MODE in
        tool-call) update '{"sessionUpdate":"tool_call","toolCallId":"t","title":"manage_task"}'; sleep 30 ;;
        plan) update '{"sessionUpdate":"plan","entries":[]}'; sleep 30 ;;
        request) printf '{"jsonrpc":"2.0","id":9,"method":"session/request_permission","params":{}}\n'; sleep 30 ;;
        model-changes)
            model=claude-test-5
            update "{\"sessionUpdate\":\"config_option_update\",$(options)}"
            sleep 30
            ;;
        refusal)
            respond '{"stopReason":"refusal"}'
            continue
            ;;
        hang)
            sh -c 'trap "" TERM; sleep 30' &
            echo $! >"$RECORD/grandchild"
            wait
            ;;
        esac
        update '{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\"issues\":[]}"}}'
        update '{"sessionUpdate":"usage_update","used":1,"size":2}'
        respond '{"stopReason":"end_turn","usage":{"inputTokens":132,"outputTokens":7}}'
        ;;
    esac
done
