#!/usr/bin/env bash
# Crash-surviving resource samples for the gate-knockout job.
# Writes numbers and phase/test names only. Every failure is swallowed so
# diagnostics cannot fail the job.
#
#   ci-gate-knockout-diag.sh start
#   ci-gate-knockout-diag.sh sample <phase> <name>
#   ci-gate-knockout-diag.sh stop
#   ci-gate-knockout-diag.sh self-test
#
# --state-root <dir>  runner PVC (default /runner-state)
# --cgroup <dir>      cgroup directory (default: this process's cgroup)
# --work <dir>        volume measured by du (default /runner-work)
#
# Writes only when <state-root> exists. Creates <state-root>/diagnostics
# mode 0700 and log files mode 0600. Does not touch .runner, .credentials*,
# or <state-root>/work.
set -u

state_root=/runner-state
cgroup_dir=
work_dir=/runner-work
cmd=
phase=start
sample_name=start

usage() {
  sed -n '2,16p' "$0"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --state-root) state_root=${2:-}; shift 2 ;;
    --cgroup) cgroup_dir=${2:-}; shift 2 ;;
    --work) work_dir=${2:-}; shift 2 ;;
    --help|-h) usage; exit 0 ;;
    start|sample|stop|loop|self-test)
      cmd=$1
      shift
      if [[ "$cmd" == sample ]]; then
        phase=${1:-unknown}
        sample_name=${2:-unknown}
        if [[ $# -ge 1 ]]; then shift; fi
        if [[ $# -ge 1 ]]; then shift; fi
      fi
      ;;
    *) shift ;;
  esac
done

script_path=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
diag_dir="$state_root/diagnostics"
pid_file="$diag_dir/sampler.pid"
phase_file="$diag_dir/current-phase"
log_file=

safe_token() {
  local value=$1
  value=${value//[^A-Za-z0-9_.:-]/_}
  printf '%s' "${value:-unknown}"
}

resolve_cgroup() {
  if [[ -n "$cgroup_dir" ]]; then
    printf '%s' "$cgroup_dir"
    return
  fi
  if [[ -r /sys/fs/cgroup/memory.current ]]; then
    printf '%s' /sys/fs/cgroup
    return
  fi
  local rel
  rel=$(awk -F: '$1=="0"{print $3}' /proc/self/cgroup 2>/dev/null || true)
  if [[ -n "$rel" && -r "/sys/fs/cgroup${rel}/memory.current" ]]; then
    printf '%s' "/sys/fs/cgroup${rel}"
    return
  fi
  printf '%s' /sys/fs/cgroup
}

read_num() {
  local path=$1
  if [[ -r "$path" ]]; then
    tr -d ' \n' < "$path" 2>/dev/null || printf 'na'
  else
    printf 'na'
  fi
}

event_count() {
  local path=$1 key=$2
  if [[ -r "$path" ]]; then
    awk -v key="$key" '$1==key {print $2; found=1} END {if (!found) print "na"}' "$path" 2>/dev/null || printf 'na'
  else
    printf 'na'
  fi
}

free_kib() {
  df -Pk "$state_root" 2>/dev/null | awk 'NR==2 {print $4}'
}

can_write() {
  local avail size
  [[ -n "$log_file" && -f "$log_file" ]] || return 1
  avail=$(free_kib)
  [[ "$avail" =~ ^[0-9]+$ ]] || return 1
  # Stop writing when the PVC has under 1GiB free.
  (( avail >= 1048576 )) || return 1
  size=$(stat -c %s "$log_file" 2>/dev/null || echo 0)
  [[ "$size" =~ ^[0-9]+$ ]] || return 1
  (( size < 5242880 )) || return 1
  return 0
}

append_line() {
  local line=$1
  can_write || return 0
  # A redirect opens and closes the file, which flushes the line.
  printf '%s\n' "$line" >> "$log_file" 2>/dev/null || true
  chmod 0600 "$log_file" 2>/dev/null || true
}

work_kib() {
  if [[ -e "$work_dir" ]]; then
    du -s "$work_dir" 2>/dev/null | awk '{print $1}'
  else
    printf 'na'
  fi
}

write_sample() {
  local why=$1 include_du=$2
  local cg now mem_current mem_peak oom oom_kill du_field=
  cg=$(resolve_cgroup)
  now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  mem_current=$(read_num "$cg/memory.current")
  mem_peak=$(read_num "$cg/memory.peak")
  oom=$(event_count "$cg/memory.events" oom)
  oom_kill=$(event_count "$cg/memory.events" oom_kill)
  if [[ "$include_du" == 1 ]]; then
    du_field=" work_kib=$(work_kib)"
  fi
  append_line "ts=${now} phase=$(safe_token "$phase") name=$(safe_token "$sample_name") why=$(safe_token "$why") memory_current=${mem_current} memory_peak=${mem_peak} oom=${oom} oom_kill=${oom_kill}${du_field}"
}

unfinished() {
  local file=$1
  [[ -f "$file" ]] || return 1
  ! grep -qx 'status=done' "$file" 2>/dev/null
}

print_unfinished() {
  local file
  shopt -s nullglob
  for file in "$diag_dir"/gate-knockout-*.log; do
    unfinished "$file" || continue
    echo "ci-gate-knockout-diag: previous unfinished ${file##*/}"
    # The file holds only numbers and phase names.
    cat "$file" 2>/dev/null || true
    printf 'status=done\n' >> "$file" 2>/dev/null || true
    chmod 0600 "$file" 2>/dev/null || true
  done
  shopt -u nullglob
}

keep_last_five() {
  local -a files=()
  local file
  shopt -s nullglob
  # Newest first. Drop the rest.
  while IFS= read -r file; do
    files+=("$file")
  done < <(find "$diag_dir" -maxdepth 1 -name 'gate-knockout-*.log' -printf '%T@ %p\n' 2>/dev/null | sort -nr | sed 's/^[^ ]* //')
  shopt -u nullglob
  local i
  for (( i=5; i<${#files[@]}; i++ )); do
    rm -f "${files[$i]}" 2>/dev/null || true
  done
}

stop_sampler() {
  local pid
  if [[ -r "$pid_file" ]]; then
    pid=$(tr -d ' \n' < "$pid_file" 2>/dev/null || true)
    if [[ "$pid" =~ ^[0-9]+$ ]]; then
      kill "$pid" 2>/dev/null || true
    fi
    rm -f "$pid_file" 2>/dev/null || true
  fi
}

start_diag() {
  [[ -d "$state_root" ]] || return 0
  mkdir -p "$diag_dir" 2>/dev/null || return 0
  chmod 0700 "$diag_dir" 2>/dev/null || true
  # Refuse to write through a symlink out of the state root.
  [[ -d "$diag_dir" && ! -L "$diag_dir" ]] || return 0
  print_unfinished
  local run attempt
  run=$(safe_token "${GITHUB_RUN_ID:-local}")
  attempt=$(safe_token "${GITHUB_RUN_ATTEMPT:-0}")
  log_file="$diag_dir/gate-knockout-${run}-${attempt}.log"
  : > "$log_file" 2>/dev/null || return 0
  chmod 0600 "$log_file" 2>/dev/null || true
  keep_last_five
  printf '%s %s\n' start start > "$phase_file" 2>/dev/null || true
  chmod 0600 "$phase_file" 2>/dev/null || true
  phase=start
  sample_name=start
  write_sample start 1
  stop_sampler
  # The sampler outlives a lost job log. Its own errors stay off the job.
  bash "$script_path" loop --state-root "$state_root" --cgroup "$(resolve_cgroup)" --work "$work_dir" \
    >/dev/null 2>&1 &
  printf '%s\n' "$!" > "$pid_file" 2>/dev/null || true
  chmod 0600 "$pid_file" 2>/dev/null || true
}

load_current_log() {
  local run attempt
  run=$(safe_token "${GITHUB_RUN_ID:-local}")
  attempt=$(safe_token "${GITHUB_RUN_ATTEMPT:-0}")
  log_file="$diag_dir/gate-knockout-${run}-${attempt}.log"
}

sample_now() {
  [[ -d "$diag_dir" ]] || return 0
  load_current_log
  printf '%s %s\n' "$phase" "$sample_name" > "$phase_file" 2>/dev/null || true
  write_sample cargo 1
}

loop_diag() {
  [[ -d "$diag_dir" ]] || return 0
  load_current_log
  local ticks=0
  while true; do
    sleep 15
    ticks=$((ticks + 1))
    if [[ -r "$phase_file" ]]; then
      read -r phase sample_name < "$phase_file" || true
    fi
    # du about once a minute; memory every 15s.
    if (( ticks % 4 == 0 )); then
      write_sample tick 1
    else
      write_sample tick 0
    fi
  done
}

stop_diag() {
  [[ -d "$diag_dir" ]] || return 0
  stop_sampler
  load_current_log
  if [[ -f "$log_file" ]] && unfinished "$log_file"; then
    phase=stop
    sample_name=stop
    write_sample stop 1
    printf 'status=done\n' >> "$log_file" 2>/dev/null || true
    chmod 0600 "$log_file" 2>/dev/null || true
  fi
}

self_test() {
  set -e
  local tmp fake_state fake_cg fake_work out mode
  tmp=$(mktemp -d)
  fake_state="$tmp/runner-state"
  fake_cg="$tmp/cgroup"
  fake_work="$tmp/work"
  mkdir -p "$fake_state" "$fake_cg" "$fake_work" "$fake_state/work"
  printf 'keep\n' > "$fake_state/.runner"
  printf 'secret\n' > "$fake_state/.credentials"
  printf 'work\n' > "$fake_state/work/marker"
  printf '100\n' > "$fake_cg/memory.current"
  printf '200\n' > "$fake_cg/memory.peak"
  printf 'oom 1\noom_kill 2\n' > "$fake_cg/memory.events"
  printf 'payload\n' > "$fake_work/blob"

  # Missing state root is a no-op.
  bash "$0" start --state-root "$tmp/missing" --cgroup "$fake_cg" --work "$fake_work"
  [[ ! -e "$tmp/missing" ]]

  GITHUB_RUN_ID=11 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" start --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"
  mode=$(stat -c %a "$fake_state/diagnostics")
  [[ "$mode" == 700 ]]
  mode=$(stat -c %a "$fake_state/diagnostics/gate-knockout-11-1.log")
  [[ "$mode" == 600 ]]
  grep -q 'memory_current=100' "$fake_state/diagnostics/gate-knockout-11-1.log"
  grep -q 'oom=1' "$fake_state/diagnostics/gate-knockout-11-1.log"
  grep -q 'oom_kill=2' "$fake_state/diagnostics/gate-knockout-11-1.log"
  grep -q 'work_kib=' "$fake_state/diagnostics/gate-knockout-11-1.log"
  # Public log: no environment dump.
  if grep -q 'GITHUB_RUN_ID' "$fake_state/diagnostics/gate-knockout-11-1.log"; then
    echo "self-test: log contains an environment name" >&2
    exit 1
  fi
  if grep -q 'PATH=' "$fake_state/diagnostics/gate-knockout-11-1.log"; then
    echo "self-test: log contains an environment assignment" >&2
    exit 1
  fi

  GITHUB_RUN_ID=11 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" sample baseline froxel_gpu --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"
  grep -q 'phase=baseline name=froxel_gpu' "$fake_state/diagnostics/gate-knockout-11-1.log"

  # Leave the file unfinished, as a killed runner would.
  GITHUB_RUN_ID=11 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" stop --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work" || true
  # stop marks done; simulate a crash by clearing that marker.
  grep -v '^status=done$' "$fake_state/diagnostics/gate-knockout-11-1.log" > "$tmp/unfinished"
  mv "$tmp/unfinished" "$fake_state/diagnostics/gate-knockout-11-1.log"
  chmod 0600 "$fake_state/diagnostics/gate-knockout-11-1.log"

  out=$(GITHUB_RUN_ID=12 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" start --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work")
  printf '%s\n' "$out" | grep -q 'previous unfinished gate-knockout-11-1.log'
  printf '%s\n' "$out" | grep -q 'phase=baseline name=froxel_gpu'
  grep -qx 'status=done' "$fake_state/diagnostics/gate-knockout-11-1.log"
  GITHUB_RUN_ID=12 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" stop --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"

  # Keep the last 5 logs.
  local n
  for n in 1 2 3 4 5 6; do
    printf 'ts=old\nstatus=done\n' > "$fake_state/diagnostics/gate-knockout-9${n}-1.log"
  done
  GITHUB_RUN_ID=13 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" start --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"
  n=$(find "$fake_state/diagnostics" -name 'gate-knockout-*.log' | wc -l)
  [[ "$n" -le 5 ]]
  GITHUB_RUN_ID=13 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" stop --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"

  # 5MiB cap: a full file does not grow.
  local capped="$fake_state/diagnostics/gate-knockout-14-1.log"
  dd if=/dev/zero of="$capped" bs=1024 count=5120 status=none
  local before after
  before=$(stat -c %s "$capped")
  GITHUB_RUN_ID=14 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" sample baseline cap --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"
  after=$(stat -c %s "$capped")
  [[ "$before" == "$after" ]]

  # Under 1GiB free: do not append.
  mkdir -p "$tmp/bin"
  cat > "$tmp/bin/df" << 'EOF'
#!/usr/bin/env bash
echo 'Filesystem 1024-blocks Used Available Capacity Mounted on'
echo 'fake 2000000 1500000 1000 99% /runner-state'
EOF
  chmod 0755 "$tmp/bin/df"
  local low="$fake_state/diagnostics/gate-knockout-15-1.log"
  printf 'ts=before\n' > "$low"
  before=$(stat -c %s "$low")
  PATH="$tmp/bin:$PATH" GITHUB_RUN_ID=15 GITHUB_RUN_ATTEMPT=1 \
    bash "$0" sample baseline lowdisk --state-root "$fake_state" --cgroup "$fake_cg" --work "$fake_work"
  after=$(stat -c %s "$low")
  [[ "$before" == "$after" ]]

  # The PVC neighbours stay untouched.
  grep -qx keep "$fake_state/.runner"
  grep -qx secret "$fake_state/.credentials"
  grep -qx work "$fake_state/work/marker"

  rm -rf "$tmp"
  echo "ci-gate-knockout-diag: self-test passed"
}

case "$cmd" in
  start) start_diag || true ;;
  sample) sample_now || true ;;
  loop) loop_diag || true ;;
  stop) stop_diag || true ;;
  self-test) self_test ;;
  *) usage; exit 0 ;;
esac
exit 0
