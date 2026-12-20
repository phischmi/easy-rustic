//! English texts.

use super::tr::*;

pub static TR: Tr = Tr {
    // base
    nav_main: "Main navigation",
    nav_overview: "Overview",
    nav_sources: "What is backed up?",
    nav_restore: "Restore files",
    nav_retention: "Retention",
    nav_history: "History",
    src_databases: "Databases",
    db_no_docker: "No access to Docker: DOCKER_HOST is missing",
    db_none: "No database marked (label rustic.pg.enable=true)",
    db_form_hint: "This source backs up every Postgres database whose container has the label <code>rustic.pg.enable=true</code>. Before each run easy-rustic makes a fresh dump with <code>pg_dump</code>; if one fails, the backup fails. User, password and database come from the container's variables (see README).",
    db_other_network: |d, n| format!("{d} (unreachable: easy-rustic is not in the network {n})"),
    nav_settings: "Settings",
    theme_label: "Appearance",
    theme_system: "System",
    theme_light: "Light",
    theme_dark: "Dark",
    switch_lang: "Auf Deutsch umschalten",
    logout: "Sign out",
    source_code: "Source code",
    footer_credit: "coded with ❤️ and 🤖",
    storage_target: "Storage target",
    local_folder: "Local folder",
    not_set_up: "not set up",
    st_no_target: "No storage target yet",
    st_no_target_text: "First enter where the backups go, e.g. Infomaniak Swiss Backup or another S3 storage.",
    st_enter_target: "Enter storage target",
    tg_intro: "Where the backups go: an S3 storage, a WebDAV storage, a server over SFTP or a REST server on a second NAS. Keys and passwords are stored in the database under /data and never shown.",
    tg_ready: "connected",
    tg_missing: "not set up yet",
    tg_error: "error",
    tg_checking: "checking",
    tg_endpoint: "S3 address",
    tg_endpoint_ph: "e.g. s3.swiss-backup04.infomaniak.com",
    tg_bucket: "Bucket",
    tg_path: "Folder in the bucket",
    tg_bucket_hint: "If the bucket does not exist yet, “Set up storage target” in the overview creates it.",
    tg_access_key: "Access key",
    tg_secret_key: "Secret key",
    tg_region: "Region",
    tg_region_hint: "Only needed if your provider asks for one; otherwise leave it empty.",
    tg_password: "Repository password",
    tg_pw_new: "leave empty: easy-rustic creates a strong password",
    tg_pw_hint: "Without this password the backups cannot be read, not even with restic in an emergency. For an existing repository enter its password. Changing it here does not change the repository, only the password easy-rustic opens it with.",
    tg_repo_env: "The address comes from <code>RUSTIC_REPOSITORY</code> and wins over the fields here.",
    tg_err_endpoint: "Enter the S3 address without a path, e.g. s3.swiss-backup04.infomaniak.com.",
    tg_err_bucket: "The bucket name needs 3 to 63 characters: lowercase letters, digits, dots and hyphens, e.g. nas-backup. You choose it freely; it is not the provider's user or project name.",
    tg_err_path: "The folder in the bucket must not contain “..”.",
    tg_err_pw: "The repository password needs at least 10 characters.",
    tg_pw_title: "Your repository password",
    tg_pw_text: "easy-rustic created this password. Store it in your password manager now: without it the backups cannot be read, not even in an emergency without easy-rustic. It is shown only this once.",
    tg_copy: "Copy",
    tg_pw_continue: "Saved it – continue",
    tg_kind: "Kind of storage target",
    tg_kind_s3: "S3 storage",
    tg_kind_s3_hint: "e.g. Infomaniak Swiss Backup, Backblaze B2, Wasabi, Hetzner, Cloudflare R2",
    tg_kind_webdav: "WebDAV",
    tg_kind_webdav_hint: "e.g. Nextcloud, kDrive, Hetzner Storage Box, pCloud",
    tg_webdav_url: "WebDAV address with folder",
    tg_webdav_ph: "e.g. https://cloud.example.com/remote.php/dav/files/name/backup",
    tg_webdav_hint: "The address including the folder the backups go to; the folder is created. Without “https://” easy-rustic assumes https.",
    tg_webdav_auth_hint: "Use an app password if the service offers one (Nextcloud, kDrive).",
    tg_err_webdav: "Enter the WebDAV address without user and password, e.g. https://cloud.example.com/remote.php/dav/files/name/backup.",
    tg_kind_sftp: "SFTP",
    tg_kind_sftp_hint: "e.g. Hetzner Storage Box, rsync.net, your own server",
    tg_sftp_host: "Server",
    tg_sftp_host_ph: "e.g. u12345.your-storagebox.de or server.example.com:2222",
    tg_sftp_path: "Folder on the server",
    tg_sftp_path_ph: "e.g. /backups/nas",
    tg_sftp_path_hint: "Created if it does not exist yet.",
    tg_sftp_key: "easy-rustic's public key",
    tg_sftp_key_hint: "easy-rustic signs in with this key, not with a password. Add it on the server to <code>~/.ssh/authorized_keys</code> or wherever your provider manages SSH keys. The private key is stored under /data/ssh.",
    tg_sftp_key_error: |e| format!("No SSH key: {e}"),
    tg_sftp_hostkey: "On the first connection easy-rustic remembers the server's key. If it changes later, easy-rustic no longer connects: protection against someone posing as your server.",
    tg_err_sftp: "Enter the server as name or name:port, e.g. box.example.de:23, and the user without @.",
    tg_err_sftp_path: "The folder on the server must not contain “..”.",
    tg_sftp_forget: "Reset server key",
    tg_kind_rest: "REST server",
    tg_kind_rest_hint: "rest-server, e.g. on a second NAS",
    tg_rest_url: "Address of the REST server",
    tg_rest_ph: "e.g. https://nas2.example.com:8000/easy-rustic",
    tg_rest_hint: "Without “http://” easy-rustic assumes http. Over the internet use https only.",
    tg_rest_user: "User",
    tg_rest_password: "Password",
    tg_rest_auth_hint: "Only needed if the rest-server requires a login (.htpasswd).",
    tg_err_rest: "Enter the address of the REST server without user and password, e.g. https://nas2:8000/easy-rustic.",
    nav_collapse: "Collapse",
    nav_expand: "Expand",
    storage_used: "Storage used",
    login_title: "Sign in",
    login_intro: "Sign in to see your backups.",
    password: "Password",
    login_failed: "The password is wrong. Please try again.",
    err_not_found: "Page not found",
    err_not_found_hint: "Go back to the overview and continue from there.",
    err_internal: "Something went wrong",
    err_internal_hint: "Reload the page. If that does not help, the container log has the cause.",
    to_overview: "To the overview",
    save: "Save",
    cancel: "Cancel",
    back: "Back",
    saved: "Saved.",
    tech_details: "Technical details",
    progress: "Progress",
    failed: "failed",
    never: "Never",
    login_locked: |m| format!("Too many failed attempts. Please try again in {m} minutes."),
    // fmt
    thousands_sep: ",",
    decimal_sep: ".",
    weekdays: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    months_short: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    greetings: ["Good morning", "Hello", "Good evening"],
    duration,
    day,
    when: |d, time| format!("{}, {time}", day(d)),
    when_in_text,
    date,
    ago,
    // overview
    no_data: "No data yet",
    retry: "Try again",
    backup_now: "Back up now",
    show_all: "Show all",
    ov_intro: "See at a glance whether your data is safe.",
    ov_metrics: "Key figures",
    ov_recent: "Recent backups",
    ov_no_runs: "No backups have run yet.",
    ov_reported_problem: "Reported problem:",
    ov_no_problem: "No problem reported. Home Assistant lets you know when a backup is missing or fails.",
    ov_to_ha: "To the Home Assistant page",
    st_init_running: "Setting up the storage target",
    st_cleanup_running: "Cleaning up old snapshots",
    st_rollover_running: "Checking the storage limit",
    st_refresh_running: "Updating figures",
    st_preparing: "Preparing …",
    st_setup: "Set up storage target",
    st_unreachable: "Storage target unreachable",
    st_no_sources: "Nothing to back up yet",
    st_no_sources_text: "Choose under “What is backed up?” which folders to back up.",
    st_no_backup: "No backup yet",
    st_no_backup_text: "Start the first backup with “Back up now”. The first one takes the longest.",
    st_no_ok_yet: "There is no successful backup yet.",
    st_all_safe: "All backed up",
    m_protected: "Data protected",
    m_no_data: "no data yet",
    m_points: "Restore points",
    m_none_yet: "none yet",
    m_restore_test: "Last restore test",
    m_test_passed: "Passed",
    m_next_test: |d| format!("next on {d}"),
    m_test_off: "automatic test turned off",
    fc_needs_week: "Forecast after 7 days of history",
    fc_exhausted: "Quota is used up",
    fc_not_growing: "Storage use is not growing",
    fc_years: "lasts more than 5 years",
    fc_weeks: "lasts only a few more weeks",
    new_data: |a| format!("{a} new data"),
    st_backup_running: |s| format!("Backing up – {s}"),
    st_restore_running: |s| format!("Restoring {s}"),
    st_measuring: |b, restore| {
        format!(
            "Measuring … · {b} {}",
            if restore { "restored" } else { "checked" }
        )
    },
    st_progress: |pct, done, total, speed, restore| {
        format!(
            "{pct} % · {done} of {total} {} · {speed}/s",
            if restore { "restored" } else { "checked" }
        )
    },
    st_eta: |d| format!("about {d} left"),
    st_queued: |n| format!(" · {n} more after this"),
    st_setup_text: |t| {
        format!(
            "The storage target ({t}) has no backup repository yet. Create it once; then you can back up."
        )
    },
    st_last_ok: |a| format!("Last successful backup: {a}."),
    st_failed: |s| format!("Backup of “{s}” failed"),
    st_last_backup: |w| format!("Last backup {w}"),
    st_sources: |n| format!("{n} sources"),
    m_in_sources: |n| {
        if n == 1 {
            "in 1 source".into()
        } else {
            format!("in {n} sources")
        }
    },
    m_no_quota: |v| format!("No quota set ({v})"),
    m_oldest: |d| format!("oldest from {d}"),
    fc_months: |m| {
        if m == 1 {
            "lasts about 1 more month".into()
        } else {
            format!("lasts about {m} more months")
        }
    },
    engine_error,
    // sources
    edit: "edit",
    name: "Name",
    folder: "Folder",
    folder_path: "Folder path",
    patterns_hint: "<code>*</code> matches any characters, <code>**</code> any number of folders.",
    src_paused: "Paused",
    src_never: "Never backed up",
    src_failed: "Failed",
    src_ok: "Backed up",
    src_add: "Add source",
    src_gap: "Not backed up:",
    src_gap_text: "This folder belongs to no source. If the NAS fails, it is gone.",
    src_gap_add: "Set up as source",
    src_none: "No source yet",
    src_none_text: "Choose which folders are backed up. You pick them from the folders mounted in compose.yml.",
    src_first: "Create the first source",
    src_size: "Size",
    src_last: "Last",
    src_excludes: "Excludes",
    src_type_folder: "Folder",
    src_type_snapshot: "NAS snapshot",
    src_type_database: "Databases",
    src_back: "Back to all sources",
    src_pick_hint: "Pick the folder below. You can choose from the folders under",
    src_loading: "Loading folders …",
    src_nas_snapshots: "NAS snapshots",
    src_snapshot_mode: "The folder holds the NAS's daily snapshots – always back up the newest",
    src_snapshot_hint: "This backs up data that is not changing. It is recorded under the folder's fixed path so every backup builds on the previous one. The newest snapshot is the one with the highest name, e.g. the latest date. If no new one appears for 36 hours, the backup fails.",
    src_newest: "Newest snapshot:",
    src_subpath: "Subfolder in the snapshot (optional)",
    src_subpath_placeholder: "e.g. Photos",
    src_description: "Description (optional)",
    src_excludes_label: "Excludes (optional, one pattern per line)",
    src_excludes_hint: "Matching files and folders are not backed up.",
    src_global_before: "Also excluded is what the",
    src_global_after: "exclude for all sources",
    src_enabled: "Active – include in the schedule and in “Back up now”",
    src_remove: "Remove source",
    src_remove_text: "The folder will no longer be backed up. Existing backups stay and can still be restored until retention cleans them up.",
    src_remove_yes: "Yes, remove source",
    src_take_folder: "Use this folder",
    src_no_subdirs: "No subfolders.",
    src_err_name: "Give the source a name, e.g. “Photos”.",
    src_err_subpath: "The subfolder must not lead upwards with “..”.",
    src_newest_in: |p| format!("newest NAS snapshot in {p}"),
    src_patterns: |n| match n {
        0 => "none".into(),
        1 => "1 pattern".into(),
        n => format!("{n} patterns"),
    },
    src_summary: |n, total, when| {
        format!(
            "{} · {total} in total · {when}",
            if n == 1 {
                "1 source".to_string()
            } else {
                format!("{n} sources")
            }
        )
    },
    src_err_path: |r| {
        format!("The folder was not found or is outside {r}. Pick it in the folder browser.")
    },
    src_err_root: |r| format!("{r} is not mounted. Mount your volumes below it in compose.yml."),
    src_err_read: |e| format!("The folder cannot be read: {e}"),
    src_remove_q: |n| format!("Remove “{n}”?"),
    sched_daily: |night, time| format!("{} at {time}", if night { "every night" } else { "daily" }),
    sched_cron: |e| format!("on schedule “{e}”"),
    // restore
    pt_week: "Weekly",
    pt_month: "Monthly",
    pt_year: "Yearly",
    rs_all_sources: "All sources",
    rs_no_folder: "This folder does not exist in this snapshot.",
    rs_source: "Source",
    rs_intro: "Pick a point in time, find the file and get it back. Your current data stays untouched.",
    rs_started_where: "You can follow the progress in the <a href=\"/\">overview</a> and see the result in the <a href=\"/history\">history</a>.",
    rs_step_point: "Pick a point in time",
    rs_points: "Points in time",
    rs_step_find: "Find files",
    rs_state: "Snapshot",
    rs_search_placeholder: "Search file names, e.g. invoice",
    rs_search: "Search files",
    rs_restore: "Restore",
    rs_nothing: "Nothing selected",
    rs_and: "and",
    rs_where: "Where to?",
    rs_to_dir: "Into the restore folder",
    rs_date: "date",
    rs_recommended: "recommended",
    rs_to_original: "To the original location",
    rs_later: "coming later",
    rs_zip: "Download the whole folder (.zip)",
    rs_empty: "Nothing to restore yet",
    rs_empty_text: "Once the first backup has run, every saved snapshot appears here.",
    rs_loading: "Loading the file list of this snapshot … The first time this can take a minute for many files.",
    rs_folder_empty: "This folder is empty.",
    rs_select: "select",
    rs_download: "Download",
    rs_truncated: "There are more matches; narrow the search.",
    rs_started: |n| {
        if n == 1 {
            "The item is being restored.".into()
        } else {
            format!("{n} items are being restored.")
        }
    },
    rs_entries: |n| {
        if n == 1 {
            "1 item".into()
        } else {
            format!("{n} items")
        }
    },
    rs_folders: |n| {
        if n == 1 {
            "1 folder".into()
        } else {
            format!("{n} folders")
        }
    },
    rs_restore_n: |n| {
        if n == 1 {
            "Restore 1 item".into()
        } else {
            format!("Restore {n} items")
        }
    },
    rs_not_found: |q| format!("Nothing found for “{q}”."),
    // retention
    save_changes: "Save changes",
    ret_title: "How long are backups kept?",
    ret_intro: "Older snapshots are thinned out automatically so the storage does not fill up.",
    ret_saved: "Saved. The new rules apply from the next cleanup.",
    ret_presets: "Presets",
    ret_in_words: "In words",
    ret_less: "Less",
    ret_more: "More",
    ret_expert: "For experts – the same in restic",
    ret_preview: "Preview",
    ret_storage_today: "Storage today",
    ret_used: "used",
    ret_cleanup: "Automatic cleanup",
    ret_cleanup_now: "Clean up now",
    cl_waiting_first: "Waiting for the first run",
    cl_regular: "Runs regularly",
    cl_busy: "Running or waiting.",
    lim_text: "When the storage gets too full, easy-rustic deletes the oldest snapshots until there is room again. The most recent snapshots are always kept.",
    lim_from: "Steps in at",
    lim_from_value: "85 % used",
    lim_keep: "Always keep",
    lim_keep_value: "last 14 days",
    lim_ha: "Home Assistant is told as soon as it steps in",
    lim_needs_quota: "Needs a quota: EASY_RUSTIC_STORAGE_QUOTA_GB is not set.",
    lim_held: "Held back: the last backup was suspiciously large. Nothing was deleted.",
    lim_too_small: "The quota is too small even though old snapshots were deleted.",
    lim_never: "Never triggered so far",
    presets: ["Lean", "Balanced", "Thorough"],
    preset_desc: [
        "Daily for a week, then one snapshot a month for half a year.",
        "Daily for two weeks, weekly for two months, monthly for a year.",
        "Daily for a month, weekly for half a year, plus yearly snapshots.",
    ],
    ret_rules: [
        "Keep one snapshot a day for",
        "Then one a week for",
        "Then one a month for",
        "Then one a year for",
    ],
    weekdays_full: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    sched_weekly: |d, time| format!("Every {} at {time}", TR.weekdays_full[d]),
    ret_estimate: |n, until, rec| {
        format!(
            "{n} snapshots, going back {until}{}",
            if rec { " · recommended" } else { "" }
        )
    },
    ret_amount,
    ret_of: |q| format!("of {q}"),
    ret_points: |d| format!("restore points with a daily backup, going back {d}"),
    ret_remove_now: |n| {
        if n == 1 {
            "The next cleanup removes 1 existing snapshot.".into()
        } else {
            format!("The next cleanup removes {n} existing snapshots.")
        }
    },
    cl_never: |next| match next {
        Some(n) => format!("Never run. First run: {n}."),
        None => "Never run.".into(),
    },
    cl_last_failed: |ago, e| format!("Failed {ago}: {e}"),
    cl_last_ok: |ago, r| format!("Last run {ago} – {r}."),
    cl_overdue: |d| format!("Not cleaned up for over {d} days"),
    lim_too_many: |m| {
        format!(
            "Stopped: more than {m} old snapshots would have to be deleted. Nothing was deleted."
        )
    },
    lim_last: |ago, n, freed| {
        format!(
            "Last {ago}: {} deleted, {freed} freed",
            if n == 1 {
                "1 snapshot".to_string()
            } else {
                format!("{n} snapshots")
            }
        )
    },
    // ha
    copied: "Copied ✓",
    ha_error: "Error",
    ha_on: "on",
    ha_off: "off",
    ha_none_yet: "none yet",
    ha_never: "never",
    ha_button: "Button",
    ha_no_publish: "nothing sent yet",
    ha_backup_running: "Backup running",
    ha_connected_mqtt: "Connected via MQTT",
    ha_intro: "reports its state live to Home Assistant. There you decide how you are notified.",
    ha_test: "Send test message",
    ha_test_running: "Test message active (60 s)",
    ha_not_connected: "Not connected yet",
    ha_not_connected_text: "Enter your MQTT broker in the settings, e.g. the Mosquitto add-on of Home Assistant.",
    ha_change: "Change connection",
    ha_set_up: "Set up now",
    ha_entities: "Entities",
    ha_disable: "disable",
    ha_enable: "enable",
    ha_when: "When is it a problem?",
    ha_switches: "Turns on",
    ha_switches_after: "– your automation reacts to it.",
    ha_active_now: "Active now:",
    ha_threshold: "Threshold",
    ha_save_rules: "Save rules",
    ha_preview: "How it looks in HA",
    ha_copy: "Copy example automation (YAML)",
    ha_show_automation: "Show automation",
    rule_no_backup: "No successful backup for",
    rule_hours: "hours",
    rule_backup_failed: "A backup failed",
    rule_storage: "Storage more than",
    rule_storage_unit: "% used",
    rule_restore_test: "Restore test failed",
    rule_later: "from milestone 4",
    rule_prune: "Cleanup has not run for",
    rule_days: "days",
    rule_rollover: "Storage limit deleted old snapshots",
    rule_rollover_blocked: "Storage limit held back after a suspiciously large backup",
    rule_quota: "Quota too small despite the storage limit",
    pr_test: "Test message from easy-rustic",
    pr_backup_failed: "The last backup failed",
    pr_rollover_blocked: "Suspiciously large backup: the storage limit deletes nothing",
    pr_quota_too_small: "The quota is too small despite the storage limit",
    ent_status: "Status",
    ent_problem: "Problem",
    ent_last_backup: "Last successful backup",
    ent_backup_button: "Start backup now",
    ent_suspicious: "Suspiciously large backup",
    ent_quota: "Quota too small",
    mq_not_set_up: "Not set up yet",
    mq_connecting: "Connecting …",
    mq_connected: "Connected",
    ha_automation: [
        "Report backup problem",
        "replace with your notification service",
        "Backup needs attention",
    ],
    ha_last_publish: |a| format!("last update {a}"),
    ha_device: |a| format!("device “{a}” via discovery"),
    ha_active: |a, n| format!("{a} of {n} active"),
    ent_model: |v| format!("Backup with {v}"),
    pr_no_backup: |h| format!("No successful backup for {h} hours"),
    pr_storage: |p| format!("Storage {p} % used"),
    pr_restore_test: "The last restore test failed",
    pr_prune_overdue: |d| format!("Not cleaned up for {d} days"),
    pr_rollover: |n| {
        if n == 1 {
            "The storage limit deleted 1 old snapshot".into()
        } else {
            format!("The storage limit deleted {n} old snapshots")
        }
    },
    pr_rollover_too_many: |m| {
        format!("The storage limit would have to delete more than {m} old snapshots and stopped")
    },
    mq_failed,
    // settings
    set_schedule_invalid: "The schedule is invalid; no automatic backups run.",
    set_err_port: "The port must be a number between 1 and 65535, usually 1883.",
    set_err_bandwidth: "Enter the bandwidth as a whole number in Mbit/s, e.g. 20, or leave it empty for unlimited.",
    set_err_host: "Enter only the broker's name or IP address, e.g. 192.168.1.10.",
    set_err_cron: "The cron expression is invalid. Example: “0 2 * * *” for every night at 02:00.",
    set_intro: "Connection to Home Assistant, schedule, hints on folders not backed up and the configuration as a file.",
    set_imported: "The configuration was applied.",
    set_mqtt_intro: "easy-rustic connects to Home Assistant through the MQTT broker, e.g. the Mosquitto add-on. Best create a separate user for easy-rustic there.",
    set_broker: "Broker (name or IP address)",
    set_broker_placeholder: "e.g. 192.168.1.10",
    set_user: "User",
    set_pw_set: "set ✓",
    set_pw_keep: "set ✓ – leave empty to keep it",
    set_pw_clear: "Delete stored password",
    set_ha_lang: "Language in Home Assistant",
    set_ha_lang_hint: "For entity names and problem texts.",
    set_advanced: "Advanced",
    set_prefix: "Discovery prefix",
    set_pw_hint: "The password is stored in the database under /data and never shown. If you do not want it there, set <code>EASY_RUSTIC_MQTT_PASSWORD_FILE</code> as a Docker secret instead.",
    set_save_connect: "Save and connect",
    set_schedule: "Schedule",
    set_daily_at: "Daily at",
    set_time: "Time",
    set_oclock: "",
    set_cron: "Custom cron expression",
    set_schedule_hint: "The NAS takes its snapshots at 01:00; a backup after that saves the fresh state.",
    set_bandwidth: "Bandwidth to the storage target",
    set_bandwidth_short: "Bandwidth",
    set_bandwidth_intro: "Limits how fast easy-rustic exchanges data with the storage target, so the first large backup does not fill your line. Applies in both directions, also when restoring. A running backup keeps its rate; a change applies to the next one.",
    set_at_most: "At most (Mbit/s)",
    set_unlimited: "unlimited",
    set_bandwidth_hint: "Leave empty for unlimited. As a rule of thumb, about half your upload speed. Only applies to S3 targets.",
    set_gaps: "Show folders not backed up",
    set_gaps_intro: "These folders appear as a warning under “What is backed up?” as long as no source contains them, e.g. the folder with VM images.",
    set_one_path: "One path per line",
    set_excludes: "Exclude for all sources",
    set_excludes_intro: "These patterns apply to every source, in addition to its own excludes. Meant for system files, recycle bins and thumbnails of the NAS.",
    set_one_pattern: "One pattern per line",
    set_excludes_hint: "A pattern without <code>/</code> matches in every folder, e.g. <code>.DS_Store</code>.",
    set_config: "Configuration as a file",
    set_config_intro: "Sources, schedules, retention, Home Assistant rules and folder hints in one TOML file. Passwords and the MQTT login are not included. The backups themselves are not affected.",
    set_export: "Export (.toml)",
    set_import: "Import file",
    set_import_hint: "You see a preview first. Only then is everything replaced.",
    set_preview: "Show preview",
    imp_title: "Import configuration",
    imp_intro: "Check what will be applied. “Replace all” overwrites sources and settings; the backups themselves are not affected.",
    imp_sources: "Sources",
    imp_removed: "will be removed",
    imp_no_sources: "No sources.",
    imp_apply: "Replace all",
    imp_unreadable: "The file could not be read. Choose an exported .toml file.",
    imp_replaced: "will be replaced",
    imp_new: "new",
    imp_none: "none",
    imp_gaps: "Folder hints",
    imp_ha: "Problem rules, hidden entities and language",
    imp_daily: "Retention must keep at least one daily snapshot.",
    imp_no_name: "A source has no name.",
    set_next: |w| format!("Next backup: {w}"),
    imp_invalid: |e| format!("The file is not a valid easy-rustic configuration: {e}"),
    imp_version: |v, ok| {
        format!("The file has version {v}; this easy-rustic version only understands version {ok}.")
    },
    imp_cron: |plan, e| {
        let name = ["backup", "cleanup", "restore test"][plan];
        format!("The {name} schedule “{e}” is not a valid cron expression.")
    },
    imp_twice: |n| format!("The source “{n}” appears twice."),
    imp_outside: |n, p, r| format!("The folder of “{n}” ({p}) is outside {r}."),
    imp_subpath: |n| format!("The subfolder of “{n}” leads upwards with “..”."),
    imp_missing: |n, p| {
        format!(
            "The folder of “{n}” does not exist here: {p}. The source is taken over, but its backups fail until the folder exists."
        )
    },
    // jobs
    h_title: "History",
    h_intro: "All backups and tasks, newest first.",
    h_empty: "Nothing has run yet.",
    h_backup: "Backup",
    h_restore: "Restore",
    h_cleanup: "Cleanup",
    h_restore_test: "Restore test",
    rt_title: "Restore test",
    rt_intro: "Checks that your backups can really be restored: reads 1 % of the stored data, restores 50 random files (up to 64 MB) into a test folder, compares them with the storage target and checks the database dumps with pg_restore. The test folder is deleted afterwards.",
    rt_hint: "Default: on the 1st of every month at 05:00 (“0 5 1 * *”). Leave empty to turn the automatic test off.",
    rt_now: "Test now",
    h_rollover: "Storage limit",
    h_refresh: "Update figures",
    h_ok: "succeeded",
    h_running: "running",
    h_waiting: "waiting",
    // statistics
    nav_stats: "Statistics",
    stat_intro: |t| match t {
        Some(t) => format!("How your backups at {t} grow and which sources take the most space."),
        None => "How your backups grow and which sources take the most space.".into(),
    },
    stat_range: "Period",
    stat_range_30: "30 days",
    stat_range_90: "90 days",
    stat_range_365: "1 year",
    stat_range_all: "All time",
    stat_stored: "Stored",
    stat_change: |d| format!("{d} in this period"),
    stat_unchanged: "unchanged in this period",
    stat_dedup: "Saved by deduplication",
    stat_dedup_sub: |b, n| {
        if n == 1 {
            format!("1 restore point would take {b}")
        } else {
            format!("{n} restore points would take {b}")
        }
    },
    stat_backups: "Backups",
    stat_success: |p, f| match f {
        0 => "all successful".into(),
        1 => format!("{p} % successful, 1 failed"),
        _ => format!("{p} % successful, {f} failed"),
    },
    stat_new: "New data",
    stat_per_day: |b| format!("Ø {b} per day"),
    stat_storage_title: "Storage over time",
    stat_storage_hint: "Stored is what the storage target holds with all restore points; data protected is the current size of your sources.",
    stat_series_stored: "Stored",
    stat_quota: "Quota",
    stat_new_title: |b| {
        match b {
            0 => "New data per day",
            1 => "New data per week",
            _ => "New data per month",
        }
        .into()
    },
    stat_new_hint: "What the backups added after deduplication. A spike means many files changed at once.",
    stat_speed_title: |b| {
        match b {
            0 => "Speed per day",
            1 => "Speed per week",
            _ => "Speed per month",
        }
        .into()
    },
    stat_speed_hint: "How much data the backups checked per second: the size of the sources divided by the duration. Unchanged files are quick, new ones have to be read and uploaded. If the value drops for good, check the network or the storage target.",
    stat_per_sec: |b| format!("{b}/s"),
    stat_col_speed: "Ø speed",
    stat_checked: "Checked",
    stat_week_of: |d| format!("Week of {d}"),
    stat_n_backups: |n| {
        if n == 1 {
            "1 backup".into()
        } else {
            format!("{n} backups")
        }
    },
    stat_short_date: |d, m| format!("{} {d}", TR.months_short[m]),
    stat_too_little: "Not enough history yet. The chart fills in after a few days of backups.",
    stat_no_backups: "No backups in this period.",
    stat_as_table: "Show as table",
    stat_col_date: "Date",
    stat_sources_title: "Sources by size",
    stat_sources_hint: "Size and files as of the last successful backup; the other columns cover the selected period.",
    stat_col_source: "Source",
    stat_col_size: "Size",
    stat_col_files: "Files",
    stat_col_new: "New data",
    stat_col_avg: "Ø per backup",
    stat_col_duration: "Ø duration",
    stat_col_dur: "Duration",
    stat_col_success: "Successful",
    stat_no_sources: "No source has been backed up yet.",
    stat_largest_title: "Largest backups",
    stat_largest_hint: "The runs of this period that added the most new data.",
    stat_col_when: "When",
    msg,
};

fn duration(h: u64, m: u64) -> String {
    match (h, m) {
        (0, 0) => "under 1 min".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn day(d: &Day) -> String {
    match d {
        Day::Today => "Today".into(),
        Day::Yesterday => "Yesterday".into(),
        Day::Date {
            weekday,
            day,
            month0,
            year,
        } => {
            let (wd, m) = (TR.weekdays[*weekday], TR.months_short[*month0]);
            match year {
                Some(y) => format!("{wd}, {m} {day} {y}"),
                None => format!("{wd}, {m} {day}"),
            }
        }
    }
}

fn when_in_text(d: &Day, time: &str) -> String {
    match d {
        Day::Today => format!("today at {time}"),
        Day::Yesterday => format!("yesterday at {time}"),
        _ => format!("on {}, {time}", day(d)),
    }
}

fn date(day: u32, month0: usize, year: Option<i32>) -> String {
    let m = TR.months[month0];
    match year {
        Some(y) => format!("{m} {day}, {y}"),
        None => format!("{m} {day}"),
    }
}

fn ago(s: i64) -> String {
    let n = |d: i64| s / d;
    match s {
        0..60 => "just now".into(),
        60..120 => "1 minute ago".into(),
        120..3600 => format!("{} minutes ago", n(60)),
        3600..7200 => "1 hour ago".into(),
        7200..86_400 => format!("{} hours ago", n(3600)),
        86_400..172_800 => "1 day ago".into(),
        _ => format!("{} days ago", n(86_400)),
    }
}

fn engine_error(k: ErrorKind) -> String {
    let (problem, next) = match k {
        ErrorKind::NotConfigured => (
            "No storage target has been entered yet.",
            "Enter it under Settings → Storage target.",
        ),
        ErrorKind::RepoMissing => (
            "The storage target is not set up yet.",
            "Set it up in the overview with “Set up storage target”.",
        ),
        ErrorKind::WrongPassword => (
            "The password for the storage target is wrong.",
            "Check the repository password under Settings → Storage target.",
        ),
        ErrorKind::Incomplete => (
            "Some files could not be read; the rest is backed up.",
            "The details show which files are affected; check their permissions.",
        ),
        ErrorKind::SourceMissing => (
            "The folder to back up was not found.",
            "Check that the folder is mounted under volumes in compose.yml.",
        ),
        ErrorKind::Unreachable => (
            "The storage target cannot be reached.",
            "Check the NAS's internet connection and the address and bucket under Settings → Storage target.",
        ),
        ErrorKind::ConnectionLost => (
            "The connection to the storage target broke off during the transfer.",
            "easy-rustic tries a backup once more after 10 minutes, otherwise at the next scheduled run.",
        ),
        ErrorKind::AccessDenied => (
            "The storage target denies access.",
            "Check the access key and secret key under Settings → Storage target.",
        ),
        ErrorKind::StorageFull => (
            "The storage target is full.",
            "Raise the quota with your provider or clean up old snapshots.",
        ),
        ErrorKind::BadConfig => (
            "The address of the storage target is invalid.",
            "Check the address and bucket under Settings → Storage target.",
        ),
        ErrorKind::Damaged => (
            "The check found errors in the storage target.",
            "The details name them. Back up again right away and check the storage target with restic check.",
        ),
        ErrorKind::SshFailed => (
            "The SSH connection to the server could not be made.",
            "Check server, port and user and whether easy-rustic's key is added there. If the server's key changed (e.g. after a reinstall), reset it under Settings → Storage target.",
        ),
        ErrorKind::Other => (
            "rustic reported an error.",
            "The details below name the cause. Then try again.",
        ),
    };
    format!("{problem} {next}")
}

fn ret_amount(unit: usize, n: u32) -> String {
    const UNITS: [(&str, &str); 4] = [
        ("day", "days"),
        ("week", "weeks"),
        ("month", "months"),
        ("year", "years"),
    ];
    let (one, many) = UNITS[unit];
    match n {
        0 => "none".into(),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn mq_failed(e: &MqttError) -> String {
    let why = match e {
        MqttError::Credentials => "The broker rejects user or password.".into(),
        MqttError::Refused(code) => format!("The broker refuses the connection ({code})."),
        MqttError::Unreachable(e) => format!("Broker unreachable: {e}."),
        MqttError::Other(e) => format!("Connection lost: {e}."),
    };
    format!("Not connected: {why}")
}

fn msg(m: &Msg) -> String {
    use crate::web::fmt::bytes;
    match m {
        Msg::Engine { kind } => engine_error(*kind),
        Msg::Unexpected { error } => format!(
            "Unexpected error: {error}. Try again; if that does not help, the log has more."
        ),
        Msg::Stopped => {
            "Stopped because the container was shut down. Start the backup again.".into()
        }
        Msg::Interrupted => "Stopped because the container was restarted.".into(),
        Msg::UnknownJob { kind } => format!("Unknown job “{kind}”."),
        Msg::SourceGone => "This source no longer exists.".into(),
        Msg::FolderMissing { path } => format!(
            "The folder {path} was not found. Check that it is mounted under volumes in compose.yml."
        ),
        Msg::NoSnapshot { path } => format!(
            "There is no NAS snapshot in {path}. Check that the NAS creates snapshots and the right folder is chosen."
        ),
        Msg::SnapshotStale { hours, newest } => format!(
            "No new NAS snapshot for {hours} hours (newest: {newest}). Check that the NAS still creates daily snapshots."
        ),
        Msg::RestoreIncomplete => "The restore request is incomplete.".into(),
        Msg::ListFailed { error } => format!("The file list could not be loaded: {error}"),
        Msg::RestoredTo { dest } => format!("Saved in {dest}"),
        Msg::Cleaned { removed, freed } => {
            let states = match removed {
                0 => "No old snapshots to remove".to_string(),
                1 => "1 old snapshot removed".to_string(),
                n => format!("{n} old snapshots removed"),
            };
            format!("{states}, {} freed, integrity checked", bytes(*freed))
        }
        Msg::EnoughSpace => "Enough space, nothing to do".into(),
        Msg::RolloverHeld => {
            "Held back: the last backup was suspiciously large, so nothing was deleted".into()
        }
        Msg::RolloverTooMany { max } => format!(
            "Stopped: more than {max} old snapshots would have to be deleted. Nothing deleted"
        ),
        Msg::NoDocker => "Databases need access to Docker. Set DOCKER_HOST to the socket proxy in compose.yml (see README).".into(),
        Msg::DockerFailed { error } => format!(
            "Docker cannot be reached through the socket proxy: {error}. Check that the proxy runs and DOCKER_HOST is right."
        ),
        Msg::NoDatabases => "No database is marked. Give the Postgres container the label rustic.pg.enable=true (see README).".into(),
        Msg::DumpFailed { database, error } => format!(
            "The dump of {database} failed: {error}. Is easy-rustic in the same Docker network as the database?"
        ),
        Msg::DumpClientTooOld { database, server, client } => format!(
            "The dump of {database} failed: the database runs Postgres {server}, but easy-rustic only has pg_dump {client}. Update easy-rustic to an image with a newer Postgres client."
        ),
        Msg::RestoreTestPassed { files, dumps } => {
            let mut s = format!("{files} files restored and verified");
            if *dumps > 0 {
                s.push_str(&format!(", {dumps} database dumps readable"));
            }
            s
        }
        Msg::RestoreTestMismatch { files } => format!(
            "{files} restored files differ from the storage target. Run the cleanup with check and look at the details."
        ),
        Msg::NothingToTest => "No backup to test yet.".into(),
        Msg::DumpUnreadable { file, error } => format!("The dump {file} cannot be read: {error}"),
        Msg::RolloverDone {
            removed,
            freed,
            too_small,
        } => {
            let mut s = match removed {
                0 => "No old snapshots that may be deleted".to_string(),
                1 => format!("1 old snapshot deleted, {} freed", bytes(*freed)),
                n => format!("{n} old snapshots deleted, {} freed", bytes(*freed)),
            };
            if *too_small {
                s.push_str(". The quota is still too small");
            }
            s
        }
    }
}
