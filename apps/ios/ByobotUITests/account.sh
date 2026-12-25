# What a person does in a browser and their agent does over HTTP, at a server on this machine. Source it.
# Copyright The byobot Authors. Licensed under Apache-2.0.

SERVER=http://127.0.0.1:8765

# Open the invite `$1` and print the sign-in key it gives.
join() {
  local page key made url="$SERVER/invite/${1##*/}"
  page=$(curl -fsS "$url")
  key=$(sed -n 's/.*<p class="key">\([^<]*\)<.*/\1/p' <<<"$page")
  made=$(sed -n 's/.*name="made" value="\([^"]*\)".*/\1/p' <<<"$page")
  curl -fsS --data-urlencode "password=$key" -d "step=finish&made=$made" "$url" | grep -q "all set"
  echo "$key"
}

# Sign an agent in to the account `$1` with the sign-in key `$2` and print its token. With `sync`, a phone.
connect() {
  local id code verifier challenge scope="read write" BACK=http://127.0.0.1:9/callback
  [ "${3-}" != sync ] || scope=sync BACK=com.example.phone:/signin
  id=$(curl -fsS --json '{"client_name": "Example coach", "redirect_uris": ["'$BACK'"],
    "token_endpoint_auth_method": "none"}' "$SERVER/oauth/register" | jq -r .client_id)
  verifier=$(openssl rand -hex 32)
  challenge=$(printf %s "$verifier" | openssl dgst -sha256 -binary | openssl base64 -A | tr '+/' '-_' | tr -d =)
  code=$(curl -fsS -o /dev/null -w '%{redirect_url}' --data-urlencode "password=$2" --data-urlencode "redirect_uri=$BACK" \
    -d "client_id=$id&response_type=code&code_challenge=$challenge&code_challenge_method=S256&account=$1" \
    --data-urlencode "scope=$scope" -d "decision=allow&changes=on" "$SERVER/oauth/authorize" | sed -n 's/.*[?&]code=\([^&]*\).*/\1/p')
  curl -fsS -d "grant_type=authorization_code&code=$code&code_verifier=$verifier&client_id=$id" \
    "$SERVER/oauth/token" | jq -r .access_token
}

# Call the command `$1` with the JSON `$2`, as the agent whose token is in AGENT.
agent() {
  curl -fsS -H "Authorization: Bearer $AGENT" --json "$2" "$SERVER/api/$1"
}

# Send what was erased in the export `$3` to the account `$1`, as another phone signed in with the key `$2`.
push() {
  local token first
  token=$(connect "$1" "$2" sync)
  sync() { curl -fsS -H "Authorization: Bearer $token" --json "$1" "$SERVER/sync"; }
  first=$(sync '{"sync": 1, "pulled": 0, "pushed": 0, "events": []}')
  sync "$(jq -c --slurpfile all "$3" '{sync, store_id, head, pulled: .head.seq, pushed: 0,
    events: [$all[] | select(.op == "erase")]}' <<<"$first")" | jq '.events | length'
}
