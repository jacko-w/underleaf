#!/bin/sh
# A stand-in for `codex app-server` in the tests. Each test writes its own copy with the three
# values below filled in, because the environment this runs in is cleared.
MODE='@MODE@'
RECORD='@RECORD@'
VERSION='@VERSION@'

if [ "$1" = "--version" ]; then
    echo "codex-cli $VERSION"
    exit 0
fi

# Only the sandboxed one is given a home of its own.
kind=plain
[ -n "$CODEX_HOME" ] && kind=contained
echo "$kind" >>"$RECORD/starts"
env >"$RECORD/env-$kind"
printf '%s\0' "$@" >"$RECORD/argv-$kind"
if [ "$kind" = contained ]; then
    echo $$ >"$RECORD/pid"
    pwd >"$RECORD/cwd"
    ls -A "$CODEX_HOME" >"$RECORD/home-entries"
    readlink "$CODEX_HOME/auth.json" >"$RECORD/link"
fi

respond() {
    printf '{"id":%s,"result":%s}\n' "$id" "$1"
}
event() {
    printf '%s\n' "$1"
}
# An item that starts in the thread.
item() {
    event "{\"method\":\"item/started\",\"params\":{\"threadId\":\"thread-1\",\"turnId\":\"turn-1\",\"item\":$1}}"
}
delta() {
    event "{\"method\":\"item/agentMessage/delta\",\"params\":{\"threadId\":\"thread-1\",\"turnId\":\"turn-1\",\"itemId\":\"$1\",\"delta\":\"$2\"}}"
}
completed() {
    event "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"thread-1\",\"turn\":{\"id\":\"turn-1\",\"status\":\"$1\",\"items\":[]${2:-}}}}"
}
spent=0

while IFS= read -r line; do
    printf '%s\n' "$line" >>"$RECORD/stdin-$kind"
    id=${line#*'"id":'}
    id=${id%%[,\}]*}
    case $line in
    *'"method":"initialize"'*)
        respond '{"userAgent":"fake"}'
        ;;
    *'"method":"initialized"'*)
        event '{"method":"remoteControl/status/changed","params":{}}'
        ;;
    *'"method":"account/read"'*)
        account='{"type":"chatgpt","planType":"pro","email":"someone@example.invalid"}'
        case $MODE in
        signed-out) account=null ;;
        api-key) account='{"type":"apiKey"}' ;;
        unknown-plan) account='{"type":"chatgpt","planType":"unknown"}' ;;
        hc-plan) account='{"type":"chatgpt","planType":"hc_consumption"}' ;;
        usage-based) account='{"type":"chatgpt","planType":"self_serve_business_usage_based"}' ;;
        automation) account='{"type":"chatgpt","planType":"enterprise_cbp_automation"}' ;;
        asks) event '{"id":7,"method":"item/tool/call","params":{}}' ;;
        esac
        case $line in
        *'"refreshToken":true'*) : >"$RECORD/renewed" ;;
        esac
        if [ "$kind" = contained ] && { [ "$MODE" = never-reads ] || { [ "$MODE" = read-fails ] && [ ! -f "$RECORD/renewed" ]; }; }; then
            printf '{"id":%s,"error":{"code":-1,"message":"Synthetic manuscript sentence"}}\n' "$id"
            continue
        fi
        respond "{\"account\":$account,\"requiresOpenaiAuth\":true}"
        ;;
    *'"method":"account/rateLimits/read"'*)
        used=12
        credits='{"hasCredits":false,"unlimited":false,"balance":"0"}'
        other=$credits
        allowed=true
        spend=false
        case $MODE in
        credits) credits='{"hasCredits":true,"unlimited":false,"balance":"0"}' ;;
        unlimited) credits='{"hasCredits":false,"unlimited":true,"balance":null}' ;;
        balance) credits='{"hasCredits":false,"unlimited":false,"balance":"5"}' ;;
        no-credits-field) credits=null ;;
        second-bucket) other='{"hasCredits":true,"unlimited":false,"balance":"9"}' ;;
        not-allowed) allowed=false ;;
        spend) spend=true ;;
        quota) used=100 ;;
        esac
        [ -f "$RECORD/quota" ] && used=100
        bucket="\"primary\":{\"usedPercent\":$used,\"windowDurationMins\":300,\"resetsAt\":981173106},\"secondary\":{\"usedPercent\":34,\"windowDurationMins\":10080,\"resetsAt\":null},\"spendControlReached\":$spend,\"rateLimitReachedType\":null"
        respond "{\"ordinaryUsageAllowed\":$allowed,\"rateLimits\":{$bucket,\"credits\":$credits},\"rateLimitsByLimitId\":{\"codex\":{$bucket,\"credits\":$other}}}"
        ;;
    *'"method":"model/list"'*)
        efforts='[{"reasoningEffort":"low"},{"reasoningEffort":"medium"},{"reasoningEffort":"high"},{"reasoningEffort":"ultra"},{"reasoningEffort":"persistent"}]'
        case $line in
        *'"cursor":"next"'*)
            respond "{\"data\":[{\"model\":\"gpt-second\",\"displayName\":\"Second\",\"hidden\":false,\"supportedReasoningEfforts\":[{\"reasoningEffort\":\"low\"}]}],\"nextCursor\":null}"
            ;;
        *)
            respond "{\"data\":[{\"model\":\"gpt-test\",\"displayName\":\"GPT Test\",\"hidden\":false,\"supportedReasoningEfforts\":$efforts},{\"model\":\"gpt-secret\",\"displayName\":\"Secret\",\"hidden\":true,\"supportedReasoningEfforts\":[]}],\"nextCursor\":\"next\"}"
            ;;
        esac
        ;;
    *'"method":"thread/start"'*)
        model=${line#*'"model":"'}
        model=${model%%'"'*}
        isolated='"isolatedDynamicTools":true,'
        sources='[]'
        ephemeral=true
        provider=openai
        case $MODE in
        not-isolated) isolated='"isolatedDynamicTools":false,' ;;
        no-isolated) isolated= ;;
        wrong-model) model=gpt-other ;;
        sources) sources='["/AGENTS.md"]' ;;
        kept) ephemeral=false ;;
        other-provider) provider=azure ;;
        esac
        respond "{$isolated\"instructionSources\":$sources,\"model\":\"$model\",\"modelProvider\":\"$provider\",\"approvalPolicy\":\"never\",\"sandbox\":{\"type\":\"readOnly\"},\"thread\":{\"id\":\"thread-1\",\"ephemeral\":$ephemeral}}"
        ;;
    *'"method":"turn/start"'*)
        echo $$ >>"$RECORD/turns"
        respond '{"turn":{"id":"turn-1","status":"inProgress","items":[]}}'
        event '{"method":"turn/started","params":{"threadId":"thread-1"}}'
        item '{"type":"userMessage","id":"u1"}'
        item '{"type":"reasoning","id":"r1"}'
        if [ -f "$RECORD/interruptible" ]; then
            delta m1 Partial
            echo waiting >"$RECORD/waiting"
            IFS= read -r line || exit 0
            printf '%s\n' "$line" >>"$RECORD/stdin-$kind"
            if [ -f "$RECORD/deaf" ]; then
                sleep 30 &
                echo $! >"$RECORD/grandchild"
                wait
            fi
            id=${line#*'"id":'}
            id=${id%%[,\}]*}
            respond '{}'
            completed interrupted
            continue
        fi
        if [ -f "$RECORD/calls" ]; then
            asked=0
            while IFS= read -r call <&3; do
                asked=$((asked + 1))
                item '{"type":"dynamicToolCall","id":"c","tool":"read_file","namespace":null}'
                event "{\"id\":$((100 + asked)),\"method\":\"item/tool/call\",\"params\":{\"threadId\":\"thread-1\",\"turnId\":\"turn-1\",\"callId\":\"c$asked\",\"namespace\":null,$call}}"
                IFS= read -r answer || exit 0
                printf '%s\n' "$answer" >>"$RECORD/answers"
            done 3<"$RECORD/calls"
        fi
        case $MODE in
        command-item) item '{"type":"commandExecution","id":"x","command":"cat"}'; sleep 30 ;;
        web-item) item '{"type":"webSearch","id":"x"}'; sleep 30 ;;
        approval) event '{"id":50,"method":"item/commandExecution/requestApproval","params":{"threadId":"thread-1"}}'; sleep 30 ;;
        tool-call) event '{"id":50,"method":"item/tool/call","params":{"threadId":"thread-1","tool":"read_file","namespace":null,"arguments":{}}}'; sleep 30 ;;
        tool-item) item '{"type":"dynamicToolCall","id":"c","tool":"read_file","namespace":null}'; sleep 30 ;;
        other-thread) event '{"method":"item/started","params":{"threadId":"thread-2","item":{"type":"agentMessage","id":"z"}}}'; sleep 30 ;;
        rerouted) event '{"method":"model/rerouted","params":{"threadId":"thread-1","fromModel":"gpt-test","toModel":"gpt-other"}}'; sleep 30 ;;
        credits-later) event '{"method":"account/rateLimits/updated","params":{"rateLimits":{"credits":{"hasCredits":true}}}}'; sleep 30 ;;
        used-up)
            event '{"method":"error","params":{"error":{"codexErrorInfo":"usageLimitExceeded","message":"Synthetic manuscript sentence"},"willRetry":false}}'
            completed failed
            continue
            ;;
        failed) completed failed ',"error":{"message":"Synthetic manuscript sentence"}'; continue ;;
        hang)
            sh -c 'trap "" TERM; sleep 30' &
            echo $! >"$RECORD/grandchild"
            wait
            ;;
        esac
        item '{"type":"agentMessage","id":"m1","text":""}'
        delta m1 '{\"issues\":[]}'
        spent=$((spent + 1))
        event "{\"method\":\"thread/tokenUsage/updated\",\"params\":{\"threadId\":\"thread-1\",\"tokenUsage\":{\"total\":{\"inputTokens\":$((132 * spent)),\"outputTokens\":$((7 * spent))}}}}"
        completed completed
        ;;
    *'"method":"account/login/start"'*)
        url=https://sign-in.example.invalid/start
        [ "$MODE" = plain-link ] && url=http://sign-in.example.invalid/start
        respond "{\"type\":\"chatgpt\",\"loginId\":\"login-1\",\"authUrl\":\"$url\"}"
        login=login-1
        success=true
        case $MODE in
        wrong-login) login=login-2 ;;
        login-fails) success=false ;;
        esac
        [ "$MODE" = login-hang ] || event "{\"method\":\"account/login/completed\",\"params\":{\"loginId\":\"$login\",\"success\":$success}}"
        ;;
    *'"method":"account/login/cancel"'* | *'"method":"account/logout"'*)
        respond '{}'
        ;;
    esac
done
