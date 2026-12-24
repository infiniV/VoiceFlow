for r in cjpais/Handy Beingpax/VoiceInk OpenWhispr/openwhispr altic-dev/FluidVoice; do n=$(basename $r)
gh api --paginate "repos/$r/issues?state=all&per_page=100" --jq '.[]|select(.pull_request==null)|{n:.number,t:.title,l:[.labels[].name],c:.created_at,s:.state,r:.reactions.total_count,k:.comments,b:((.body//"")[0:700])}' > raw/issues_$n.jsonl 2>raw/err_$n; wc -l raw/issues_$n.jsonl; done
