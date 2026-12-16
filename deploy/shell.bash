# byobot's prompt, and on sign-in its turtle and the server's status. Sourced from ~/.bashrc.

[[ $- == *i* ]] || return

if [[ -z ${NO_COLOR-} ]]; then
    PS1='\[\e[38;5;198m\]\u@\h\[\e[0m\] \[\e[1m\]\w\[\e[0m\] \$ '
else
    PS1='\u@\h \w \$ '
fi

byobot_welcome() {
    local now dim='' off='' ok='' bad='' warn=''
    now=$(date +%s)
    if [[ -z ${NO_COLOR-} ]]; then
        dim=$'\e[2m' off=$'\e[0m' ok=$'\e[32m●\e[0m' bad=$'\e[31m●\e[0m' warn=$'\e[33m●\e[0m'
    else
        ok='●' bad='●' warn='●'
    fi
    ago() {
        local s=$((now - $1))
        if ((s < 120)); then echo "just now"
        elif ((s < 7200)); then echo "$((s / 60)) minutes ago"
        elif ((s < 172800)); then echo "$((s / 3600)) hours ago"
        else echo "$((s / 86400)) days ago"; fi
    }
    line() { printf '  %s%-8s%s %s\n' "$dim" "$1" "$off" "$2"; }
    unit() {
        local key value
        load='' state='' result='' at=''
        while IFS='=' read -r key value; do
            case $key in
                LoadState) load=$value ;;
                ActiveState) state=$value ;;
                Result) result=$value ;;
                StateChangeTimestamp) at=${value#@} ;;
            esac
        done < <(systemctl show "$1" --timestamp=unix -p LoadState -p ActiveState -p Result -p StateChangeTimestamp)
    }

    # byobot alone greets a terminal with its turtle and version on stderr; drop the help.
    command -v byobot >/dev/null && byobot >/dev/null

    local load state result at url
    unit byobot.service
    if [[ $load == loaded ]]; then
        url=$(sed -n 's/^BYOBOT_URL=//p' /etc/byobot/host.env 2>/dev/null)
        if [[ $state == active ]]; then line server "$ok running  $url"; else line server "$bad $state  $url"; fi
    fi

    if [[ -x /usr/local/bin/byobot ]]; then
        local updated
        updated="$(ago "$(stat -c %Y /usr/local/bin/byobot)")"
        unit byobot-update.service
        [[ $load == loaded && $result != success ]] && updated+="  $bad last update failed $(ago "$at")"
        line updated "$updated"
    fi

    unit byobot-backup.service
    if [[ $load == loaded ]]; then
        if [[ $state == activating ]]; then line backup "$warn running now"
        elif [[ -z $at ]]; then line backup "$warn none since the server started"
        elif [[ $result == success ]]; then line backup "$ok $(ago "$at")"
        else line backup "$bad failed $(ago "$at"), see journalctl -u byobot-backup"; fi
    fi

    local dir=/var/lib/byobot avail used
    [[ -d $dir ]] || dir=/
    read -r avail used < <(df -h --output=avail,pcent "$dir" | tail -n 1)
    line disk "$avail free, $used used"

    [[ -e /run/reboot-required ]] && line restart "$warn needed to finish installing updates: sudo reboot"
    echo
    unset -f ago line unit
}

shopt -q login_shell && byobot_welcome
unset -f byobot_welcome
