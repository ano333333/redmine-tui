//! YAML fixture からローカル Redmine 用の初期化 SQL を生成し、Docker Compose 経由で適用する。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};
use yaml_rust::{Yaml, YamlLoader};

const ACTIVITY_ID_OFFSET: u32 = 10_000;
const REDMINE_FILES_DIR: &str = "/usr/src/redmine/files";
const REDMINE_TUI_TEST_API_USER_ID: u32 = 1;
/// Redmineが作成する組み込みrole（Non member、Anonymous）のIDと重ならない値にする。
const FIXTURE_ROLE_ID: u32 = 3;
const FIXTURE_ROLE_PERMISSIONS: &str = "---\n- :view_issues\n- :add_issues\n- :edit_issues\n- :add_issue_notes\n- :edit_issue_notes\n- :edit_own_issue_notes\n- :view_time_entries\n- :log_time\n";
pub(crate) const REDMINE_TUI_TEST_API_KEY: &str = "0123456789abcdef0123456789abcdef01234567";

pub(crate) fn seed_redmine(args: Vec<String>) -> Result<(), String> {
    let mut dry_run = false;
    let mut datas_dir = PathBuf::from("datas");
    let mut reset_sql_path = PathBuf::from("docker/redmine/fresh_test_data.sql");
    let mut compose_file = PathBuf::from("compose.redmine.yml");
    let mut project_name = None;
    let mut args = args.into_iter();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--datas-dir" => {
                datas_dir = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--datas-dir requires a path".to_string())?,
                );
            }
            "--reset-sql" => {
                reset_sql_path = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--reset-sql requires a path".to_string())?,
                );
            }
            "--compose-file" => {
                compose_file = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--compose-file requires a path".to_string())?,
                );
            }
            "--project-name" => {
                project_name = Some(args.next().ok_or_else(|| {
                    "--project-name requires a docker compose project name".to_string()
                })?);
            }
            "--help" | "-h" => {
                println!("{}", crate::usage());
                return Ok(());
            }
            other => {
                return Err(format!(
                    "unknown seed-redmine option: {other}\n\n{}",
                    crate::usage()
                ));
            }
        }
    }

    let seed = SeedData::load(&datas_dir)?;
    let sql = seed_data_sql(&seed, &reset_sql_path)?;
    if dry_run {
        print!("{sql}");
        return Ok(());
    }

    run_mysql(&compose_file, project_name.as_deref(), &sql)?;
    for attachment in &seed.attachments {
        put_attachment_file(&compose_file, project_name.as_deref(), attachment)?;
    }
    Ok(())
}

/// 添付ファイルの行が参照するファイル本体を、Redmineの保存先へ置く。
///
/// 同じパスのファイルは上書きする。再seedで消えた添付ファイルの本体は削除しない。
fn put_attachment_file(
    compose_file: &Path,
    project_name: Option<&str>,
    attachment: &AttachmentRecord,
) -> Result<(), String> {
    let mut command = Command::new("docker");
    command.arg("compose").arg("-f").arg(compose_file);
    if let Some(project_name) = project_name {
        command.arg("-p").arg(project_name);
    }

    let mut child = command
        .arg("exec")
        .arg("-T")
        // rootで作ると、Redmineがupload時に同じ年のディレクトリへ書き込めなくなる。
        .arg("--user")
        .arg("redmine")
        .arg("redmine")
        .arg("sh")
        .arg("-c")
        .arg("mkdir -p \"$(dirname \"$1\")\" && cat > \"$1\"")
        .arg("sh")
        .arg(format!(
            "{REDMINE_FILES_DIR}/{}/{}",
            attachment.disk_directory(),
            attachment.disk_filename()
        ))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to start docker compose attachment copy: {err}"))?;

    child
        .stdin
        .as_mut()
        .ok_or_else(|| "failed to open attachment copy stdin".to_string())?
        .write_all(&attachment.content)
        .map_err(|err| format!("failed to write attachment file: {err}"))?;

    let status = child
        .wait()
        .map_err(|err| format!("failed to wait for attachment copy: {err}"))?;
    if !status.success() {
        return Err(format!(
            "attachment copy for {} failed with status: {status}",
            attachment.filename
        ));
    }
    Ok(())
}

fn run_mysql(compose_file: &Path, project_name: Option<&str>, sql: &str) -> Result<(), String> {
    let mut command = Command::new("docker");
    command.arg("compose").arg("-f").arg(compose_file);
    if let Some(project_name) = project_name {
        command.arg("-p").arg(project_name);
    }

    let mut child = command
        .arg("exec")
        .arg("-T")
        .arg("db")
        .arg("sh")
        .arg("-lc")
        .arg(mysql_shell_command())
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to start docker compose mysql command: {err}"))?;

    child
        .stdin
        .as_mut()
        .ok_or_else(|| "failed to open mysql stdin".to_string())?
        .write_all(sql.as_bytes())
        .map_err(|err| format!("failed to write seed SQL to mysql stdin: {err}"))?;

    let status = child
        .wait()
        .map_err(|err| format!("failed to wait for mysql command: {err}"))?;
    if !status.success() {
        return Err(format!("mysql seed command failed with status: {status}"));
    }

    Ok(())
}

fn mysql_shell_command() -> &'static str {
    "mysql --default-character-set=utf8mb4 -u\"$MYSQL_USER\" -p\"$MYSQL_PASSWORD\" \"$MYSQL_DATABASE\""
}

#[cfg(test)]
fn load_seed_data_sql(datas_dir: &Path, reset_sql_path: &Path) -> Result<String, String> {
    seed_data_sql(&SeedData::load(datas_dir)?, reset_sql_path)
}

fn seed_data_sql(seed: &SeedData, reset_sql_path: &Path) -> Result<String, String> {
    let mut sql = fs::read_to_string(reset_sql_path)
        .map_err(|err| format!("failed to read {}: {err}", reset_sql_path.display()))?;
    if !sql.ends_with('\n') {
        sql.push('\n');
    }
    sql.push('\n');
    sql.push_str(&seed.to_sql());
    Ok(sql)
}

#[derive(Debug)]
struct NamedRecord {
    id: u32,
    name: String,
}

#[derive(Debug)]
struct ProjectScopedRecord {
    id: u32,
    name: String,
    project_id: u32,
}

#[derive(Debug)]
struct IssueStatusRecord {
    id: u32,
    name: String,
    is_closed: bool,
}

#[derive(Debug)]
struct ActivityRecord {
    id: u32,
    name: String,
    is_default: bool,
}

#[derive(Debug)]
struct CustomFieldRecord {
    id: u32,
    /// Redmineの`custom_fields.type`の値。
    type_name: &'static str,
    name: String,
    field_format: String,
    multiple: bool,
    possible_values: Vec<String>,
    enumerations: Vec<NamedRecord>,
    tracker_ids: Vec<u32>,
}

#[derive(Debug)]
struct CustomValueRecord {
    custom_field_id: u32,
    values: Vec<String>,
}

#[derive(Debug)]
struct IssueRecord {
    id: u32,
    subject: String,
    author_id: u32,
    created_on: String,
    updated_on: String,
    project_id: u32,
    tracker_id: u32,
    status_id: u32,
    priority_id: u32,
    assigned_to_id: Option<u32>,
    target_version_id: Option<u32>,
    start_date: Option<String>,
    due_date: Option<String>,
    done_ratio: u16,
    estimated_hours: Option<f64>,
    category_id: Option<u32>,
    description: String,
    parent_id: Option<u32>,
    custom_values: Vec<CustomValueRecord>,
}

#[derive(Debug)]
struct JournalRecord {
    id: u32,
    issue_id: u32,
    user: String,
    updated_on: String,
    notes: String,
    details: Vec<JournalDetailRecord>,
}

#[derive(Debug)]
struct JournalDetailRecord {
    detail_type: String,
    name: String,
    old: Option<String>,
    new: Option<String>,
}

#[derive(Debug)]
struct AttachmentRecord {
    id: u32,
    issue_id: u32,
    filename: String,
    content_type: Option<String>,
    description: String,
    author: String,
    created_on: String,
    content: Vec<u8>,
}

impl AttachmentRecord {
    /// Redmineがuploadで使う`YYYY/MM`形式を、作成日から作る。
    fn disk_directory(&self) -> String {
        let date = self.created_on.replace('/', "-");
        format!("{}/{}", &date[0..4], &date[5..7])
    }

    /// Redmineがuploadで使う`YYMMDDHHMMSS_ファイル名`形式を、作成日の0時として作る。
    fn disk_filename(&self) -> String {
        let date = self.created_on.replace(['-', '/'], "");
        format!("{}000000_{}", &date[2..8], self.filename)
    }
}

#[derive(Debug)]
struct SeedData {
    projects: Vec<NamedRecord>,
    users: Vec<NamedRecord>,
    trackers: Vec<NamedRecord>,
    statuses: Vec<IssueStatusRecord>,
    priorities: Vec<NamedRecord>,
    versions: Vec<ProjectScopedRecord>,
    categories: Vec<ProjectScopedRecord>,
    activities: Vec<ActivityRecord>,
    custom_fields: Vec<CustomFieldRecord>,
    issues: Vec<IssueRecord>,
    journals: BTreeMap<u32, JournalRecord>,
    attachments: Vec<AttachmentRecord>,
}

impl SeedData {
    fn load(datas_dir: &Path) -> Result<Self, String> {
        Ok(Self {
            projects: load_named_records(datas_dir.join("projects.yml"), "projects")?,
            users: load_named_records(datas_dir.join("users.yml"), "users")?,
            trackers: load_named_records(datas_dir.join("trackers.yml"), "trackers")?,
            statuses: load_issue_statuses(datas_dir.join("issue_statuses.yml"))?,
            priorities: load_named_records(datas_dir.join("priorities.yml"), "priorities")?,
            versions: load_project_scoped_records(
                datas_dir.join("target_versions.yml"),
                "target_versions",
            )?,
            categories: load_project_scoped_records(
                datas_dir.join("categories.yml"),
                "categories",
            )?,
            activities: load_activities(datas_dir.join("time_entity_activities.yml"))?,
            custom_fields: load_custom_fields(datas_dir.join("custom_fields.yml"))?,
            issues: load_issues(&datas_dir.join("issues"))?,
            journals: load_journals(&datas_dir.join("journals"))?,
            attachments: load_attachments(
                &datas_dir.join("attachments"),
                &datas_dir.join("attachment_files"),
            )?,
        })
    }

    fn to_sql(&self) -> String {
        let mut sql = String::new();
        sql.push_str("START TRANSACTION;\n\n");
        self.push_users_sql(&mut sql);
        self.push_api_access_sql(&mut sql);
        self.push_trackers_sql(&mut sql);
        self.push_issue_statuses_sql(&mut sql);
        self.push_enumerations_sql(&mut sql);
        self.push_projects_sql(&mut sql);
        self.push_project_support_sql(&mut sql);
        self.push_role_sql(&mut sql);
        self.push_members_sql(&mut sql);
        self.push_workflows_sql(&mut sql);
        self.push_versions_sql(&mut sql);
        self.push_categories_sql(&mut sql);
        self.push_custom_fields_sql(&mut sql);
        self.push_issues_sql(&mut sql);
        self.push_custom_values_sql(&mut sql);
        self.push_journals_sql(&mut sql);
        self.push_attachments_sql(&mut sql);
        sql.push_str("COMMIT;\n");
        sql
    }

    fn push_users_sql(&self, sql: &mut String) {
        sql.push_str(
            "UPDATE users SET must_change_passwd = 0 WHERE login = 'admin' AND must_change_passwd = 1;\n\n",
        );

        sql.push_str("INSERT INTO users (id, login, hashed_password, firstname, lastname, admin, status, language, auth_source_id, created_on, updated_on, type, mail_notification, salt, must_change_passwd) VALUES\n");
        push_values(
            sql,
            self.users.iter().map(|user| {
                let login = sql_string(&format!("redmine-tui-{}", user.name));
                format!(
                    "({}, {}, '', {}, 'Fixture', 0, 1, '', NULL, {}, {}, 'User', 'only_my_events', '', 0)",
                    db_user_id(user.id),
                    login,
                    sql_string(&user.name),
                    sql_datetime("2026/01/01"),
                    sql_datetime("2026/01/01")
                )
            }),
        );
        sql.push_str(";\n\n");

        sql.push_str("INSERT INTO email_addresses (user_id, address, is_default, notify, created_on, updated_on) VALUES\n");
        push_values(
            sql,
            self.users.iter().map(|user| {
                format!(
                    "({}, {}, 1, 1, {}, {})",
                    db_user_id(user.id),
                    sql_string(&format!("redmine-tui-{}@example.test", user.name)),
                    sql_datetime("2026/01/01"),
                    sql_datetime("2026/01/01")
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_api_access_sql(&self, sql: &mut String) {
        sql.push_str(
            "DELETE FROM settings WHERE name IN ('rest_api_enabled', 'login_required');\n\n",
        );

        sql.push_str("INSERT INTO settings (name, value, updated_on) VALUES\n");
        push_values(
            sql,
            [
                "('rest_api_enabled', '1', CURRENT_TIMESTAMP)".to_string(),
                "('login_required', '1', CURRENT_TIMESTAMP)".to_string(),
            ],
        );
        sql.push_str(";\n\n");

        sql.push_str("DELETE FROM tokens WHERE action = 'api' AND value = ");
        sql.push_str(&sql_string(REDMINE_TUI_TEST_API_KEY));
        sql.push_str(";\n\n");

        sql.push_str(
            "INSERT INTO tokens (user_id, action, value, created_on, updated_on) VALUES\n",
        );
        push_values(
            sql,
            [format!(
                "({}, 'api', {}, {}, {})",
                REDMINE_TUI_TEST_API_USER_ID,
                sql_string(REDMINE_TUI_TEST_API_KEY),
                sql_datetime("2026/01/01"),
                sql_datetime("2026/01/01")
            )],
        );
        sql.push_str(";\n\n");
    }

    fn push_trackers_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO trackers (id, name, description, position, is_in_roadmap, fields_bits, default_status_id) VALUES\n");
        push_values(
            sql,
            self.trackers.iter().enumerate().map(|(index, tracker)| {
                format!(
                    "({}, {}, '', {}, 1, 0, {})",
                    tracker.id,
                    sql_string(&tracker.name),
                    index + 1,
                    self.statuses.first().map(|status| status.id).unwrap_or(1)
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_issue_statuses_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO issue_statuses (id, name, is_closed, position, default_done_ratio) VALUES\n");
        push_values(
            sql,
            self.statuses.iter().enumerate().map(|(index, status)| {
                format!(
                    "({}, {}, {}, {}, NULL)",
                    status.id,
                    sql_string(&status.name),
                    bool_int(status.is_closed),
                    index + 1
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_enumerations_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO enumerations (id, name, position, is_default, type, active, project_id, parent_id, position_name) VALUES\n");
        let priority_values = self.priorities.iter().enumerate().map(|(index, priority)| {
            format!(
                "({}, {}, {}, {}, 'IssuePriority', 1, NULL, NULL, NULL)",
                priority.id,
                sql_string(&priority.name),
                index + 1,
                bool_int(index == 0)
            )
        });
        let activity_values = self.activities.iter().enumerate().map(|(index, activity)| {
            format!(
                "({}, {}, {}, {}, 'TimeEntryActivity', 1, NULL, NULL, NULL)",
                db_activity_id(activity.id),
                sql_string(&activity.name),
                index + 1,
                bool_int(activity.is_default)
            )
        });
        push_values(sql, priority_values.chain(activity_values));
        sql.push_str(";\n\n");
    }

    fn push_projects_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO projects (id, name, description, homepage, is_public, parent_id, created_on, updated_on, identifier, status, lft, rgt, inherit_members) VALUES\n");
        push_values(
            sql,
            self.projects.iter().enumerate().map(|(index, project)| {
                format!(
                    "({}, {}, 'Seeded from redmine-tui datas fixtures.', '', 1, NULL, {}, {}, {}, 1, {}, {}, 0)",
                    project.id,
                    sql_string(&project.name),
                    sql_datetime("2026/01/01"),
                    sql_datetime("2026/01/01"),
                    sql_string(&project_identifier(&project.name)),
                    index * 2 + 1,
                    index * 2 + 2
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_project_support_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO projects_trackers (project_id, tracker_id) VALUES\n");
        push_values(
            sql,
            self.projects.iter().flat_map(|project| {
                self.trackers
                    .iter()
                    .map(move |tracker| format!("({}, {})", project.id, tracker.id))
            }),
        );
        sql.push_str(";\n\n");

        sql.push_str("INSERT INTO enabled_modules (project_id, name) VALUES\n");
        push_values(
            sql,
            self.projects.iter().flat_map(|project| {
                ["issue_tracking", "time_tracking"]
                    .into_iter()
                    .map(move |name| format!("({}, {})", project.id, sql_string(name)))
            }),
        );
        sql.push_str(";\n\n");
    }

    /// 担当者の設定とstatus変更にはproject memberのroleとworkflowが必要なため、fixture userに共通のroleを与える。
    fn push_role_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO roles (id, name, position, assignable, builtin, permissions, issues_visibility, users_visibility, time_entries_visibility, all_roles_managed) VALUES\n");
        push_values(
            sql,
            [format!(
                "({FIXTURE_ROLE_ID}, 'Developer', 1, 1, 0, {}, 'all', 'all', 'all', 1)",
                sql_string(FIXTURE_ROLE_PERMISSIONS)
            )],
        );
        sql.push_str(";\n\n");
    }

    fn push_members_sql(&self, sql: &mut String) {
        let members = self
            .projects
            .iter()
            .flat_map(|project| self.users.iter().map(move |user| (project.id, user.id)))
            .enumerate()
            .map(|(index, (project_id, user_id))| (index + 1, project_id, user_id))
            .collect::<Vec<_>>();

        sql.push_str(
            "INSERT INTO members (id, user_id, project_id, created_on, mail_notification) VALUES\n",
        );
        push_values(
            sql,
            members.iter().map(|(member_id, project_id, user_id)| {
                format!(
                    "({member_id}, {}, {project_id}, {}, 0)",
                    db_user_id(*user_id),
                    sql_datetime("2026/01/01")
                )
            }),
        );
        sql.push_str(";\n\n");

        sql.push_str("INSERT INTO member_roles (member_id, role_id, inherited_from) VALUES\n");
        push_values(
            sql,
            members
                .iter()
                .map(|(member_id, _, _)| format!("({member_id}, {FIXTURE_ROLE_ID}, NULL)")),
        );
        sql.push_str(";\n\n");
    }

    fn push_workflows_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO workflows (tracker_id, old_status_id, new_status_id, role_id, assignee, author, type) VALUES\n");
        push_values(
            sql,
            self.trackers.iter().flat_map(|tracker| {
                self.statuses.iter().flat_map(move |old_status| {
                    self.statuses
                        .iter()
                        .filter(move |new_status| new_status.id != old_status.id)
                        .map(move |new_status| {
                            format!(
                                "({}, {}, {}, {FIXTURE_ROLE_ID}, 0, 0, 'WorkflowTransition')",
                                tracker.id, old_status.id, new_status.id
                            )
                        })
                })
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_versions_sql(&self, sql: &mut String) {
        if self.versions.is_empty() {
            return;
        }
        sql.push_str("INSERT INTO versions (id, project_id, name, description, effective_date, created_on, updated_on, wiki_page_title, status, sharing) VALUES\n");
        push_values(
            sql,
            self.versions.iter().map(|version| {
                format!(
                    "({}, {}, {}, '', NULL, {}, {}, NULL, 'open', 'none')",
                    version.id,
                    version.project_id,
                    sql_string(&version.name),
                    sql_datetime("2026/01/01"),
                    sql_datetime("2026/01/01")
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_categories_sql(&self, sql: &mut String) {
        if self.categories.is_empty() {
            return;
        }
        sql.push_str(
            "INSERT INTO issue_categories (id, project_id, name, assigned_to_id) VALUES\n",
        );
        push_values(
            sql,
            self.categories.iter().map(|category| {
                format!(
                    "({}, {}, {}, NULL)",
                    category.id,
                    category.project_id,
                    sql_string(&category.name)
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_custom_fields_sql(&self, sql: &mut String) {
        if self.custom_fields.is_empty() {
            return;
        }
        sql.push_str("INSERT INTO custom_fields (id, type, name, field_format, possible_values, `regexp`, is_required, is_for_all, is_filter, position, searchable, editable, visible, multiple) VALUES\n");
        push_values(
            sql,
            self.custom_fields.iter().enumerate().map(|(index, field)| {
                let possible_values = if field.possible_values.is_empty() {
                    "NULL".to_string()
                } else {
                    sql_string(&yaml_string_list(&field.possible_values))
                };
                format!(
                    "({}, '{}', {}, {}, {}, '', 0, 1, 1, {}, 0, 1, 1, {})",
                    field.id,
                    field.type_name,
                    sql_string(&field.name),
                    sql_string(&field.field_format),
                    possible_values,
                    index + 1,
                    bool_int(field.multiple)
                )
            }),
        );
        sql.push_str(";\n\n");

        let tracker_values = self
            .custom_fields
            .iter()
            .flat_map(|field| {
                field
                    .tracker_ids
                    .iter()
                    .map(move |tracker_id| format!("({}, {tracker_id})", field.id))
            })
            .collect::<Vec<_>>();
        if !tracker_values.is_empty() {
            sql.push_str(
                "INSERT INTO custom_fields_trackers (custom_field_id, tracker_id) VALUES\n",
            );
            push_values(sql, tracker_values);
            sql.push_str(";\n\n");
        }

        let enumeration_values = self
            .custom_fields
            .iter()
            .flat_map(|field| {
                field
                    .enumerations
                    .iter()
                    .enumerate()
                    .map(move |(index, enumeration)| {
                        format!(
                            "({}, {}, {}, 1, {})",
                            enumeration.id,
                            field.id,
                            sql_string(&enumeration.name),
                            index + 1
                        )
                    })
            })
            .collect::<Vec<_>>();
        if !enumeration_values.is_empty() {
            sql.push_str("INSERT INTO custom_field_enumerations (id, custom_field_id, name, active, position) VALUES\n");
            push_values(sql, enumeration_values);
            sql.push_str(";\n\n");
        }
    }

    fn push_issues_sql(&self, sql: &mut String) {
        let closed_status_ids = self
            .statuses
            .iter()
            .filter(|status| status.is_closed)
            .map(|status| status.id)
            .collect::<BTreeSet<_>>();

        sql.push_str("INSERT INTO issues (id, tracker_id, project_id, subject, description, due_date, category_id, status_id, assigned_to_id, priority_id, fixed_version_id, author_id, lock_version, created_on, updated_on, start_date, done_ratio, estimated_hours, parent_id, root_id, lft, rgt, is_private, closed_on) VALUES\n");
        push_values(
            sql,
            self.issues.iter().map(|issue| {
                let closed_on = if closed_status_ids.contains(&issue.status_id) {
                    sql_datetime(&issue.updated_on)
                } else {
                    "NULL".to_string()
                };
                format!(
                    "({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, 0, {}, {}, {}, {}, {}, NULL, {}, 1, 2, 0, {})",
                    issue.id,
                    issue.tracker_id,
                    issue.project_id,
                    sql_string(&issue.subject),
                    sql_string(&issue.description),
                    sql_date_option(issue.due_date.as_deref()),
                    sql_option_u32(issue.category_id),
                    issue.status_id,
                    sql_option_u32(issue.assigned_to_id),
                    issue.priority_id,
                    sql_option_u32(issue.target_version_id),
                    db_user_id(issue.author_id),
                    sql_datetime(&issue.created_on),
                    sql_datetime(&issue.updated_on),
                    sql_date_option(issue.start_date.as_deref()),
                    issue.done_ratio,
                    sql_option_f64(issue.estimated_hours),
                    issue.id,
                    closed_on
                )
            }),
        );
        sql.push_str(";\n\n");

        for update in issue_tree_updates(&self.issues) {
            sql.push_str(&update);
            sql.push('\n');
        }
        sql.push('\n');
    }

    fn push_custom_values_sql(&self, sql: &mut String) {
        let values = self
            .issues
            .iter()
            .flat_map(|issue| {
                issue.custom_values.iter().flat_map(move |custom_value| {
                    custom_value.values.iter().map(move |value| {
                        format!(
                            "('Issue', {}, {}, {})",
                            issue.id,
                            custom_value.custom_field_id,
                            sql_string(value)
                        )
                    })
                })
            })
            .collect::<Vec<_>>();
        if values.is_empty() {
            return;
        }
        sql.push_str("INSERT INTO custom_values (customized_type, customized_id, custom_field_id, value) VALUES\n");
        push_values(sql, values);
        sql.push_str(";\n\n");
    }

    fn push_journals_sql(&self, sql: &mut String) {
        let user_ids_by_name = self
            .users
            .iter()
            .map(|user| (user.name.as_str(), db_user_id(user.id)))
            .collect::<BTreeMap<_, _>>();

        let journals = self
            .journals
            .values()
            .map(|journal| {
                let user_id = user_ids_by_name
                    .get(journal.user.as_str())
                    .copied()
                    .unwrap_or(1);
                (journal, journal.issue_id, user_id)
            })
            .collect::<Vec<_>>();

        if journals.is_empty() {
            return;
        }

        sql.push_str("INSERT INTO journals (id, journalized_id, journalized_type, user_id, notes, created_on, updated_on, private_notes) VALUES\n");
        push_values(
            sql,
            journals.iter().map(|(journal, issue_id, user_id)| {
                format!(
                    "({}, {}, 'Issue', {}, {}, {}, {}, 0)",
                    journal.id,
                    issue_id,
                    user_id,
                    sql_string(&journal.notes),
                    sql_datetime(&journal.updated_on),
                    sql_datetime(&journal.updated_on)
                )
            }),
        );
        sql.push_str(";\n\n");

        let detail_values = journals
            .iter()
            .flat_map(|(journal, _, _)| {
                journal.details.iter().map(move |detail| {
                    format!(
                        "({}, {}, {}, {}, {})",
                        journal.id,
                        sql_string(&detail.detail_type),
                        sql_string(&detail.name),
                        sql_string_option(detail.old.as_deref()),
                        sql_string_option(detail.new.as_deref())
                    )
                })
            })
            .collect::<Vec<_>>();

        if !detail_values.is_empty() {
            sql.push_str("INSERT INTO journal_details (journal_id, property, prop_key, old_value, value) VALUES\n");
            push_values(sql, detail_values);
            sql.push_str(";\n\n");
        }
    }

    fn push_attachments_sql(&self, sql: &mut String) {
        if self.attachments.is_empty() {
            return;
        }
        let user_ids_by_name = self
            .users
            .iter()
            .map(|user| (user.name.as_str(), db_user_id(user.id)))
            .collect::<BTreeMap<_, _>>();

        sql.push_str("INSERT INTO attachments (id, container_id, container_type, filename, disk_filename, filesize, content_type, digest, downloads, author_id, created_on, description, disk_directory) VALUES\n");
        push_values(
            sql,
            self.attachments.iter().map(|attachment| {
                let author_id = user_ids_by_name
                    .get(attachment.author.as_str())
                    .copied()
                    .unwrap_or(1);
                format!(
                    "({}, {}, 'Issue', {}, {}, {}, {}, {}, 0, {}, {}, {}, {})",
                    attachment.id,
                    attachment.issue_id,
                    sql_string(&attachment.filename),
                    sql_string(&attachment.disk_filename()),
                    attachment.content.len(),
                    sql_string_option(attachment.content_type.as_deref()),
                    sql_string(&sha256_hex(&attachment.content)),
                    author_id,
                    sql_datetime(&attachment.created_on),
                    sql_string(&attachment.description),
                    sql_string(&attachment.disk_directory())
                )
            }),
        );
        sql.push_str(";\n\n");
    }
}

fn sha256_hex(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn load_attachments(dir: &Path, files_dir: &Path) -> Result<Vec<AttachmentRecord>, String> {
    let mut paths = numbered_yaml_paths(dir)?;
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let yaml = read_yaml(&path)?;
            let file_path = files_dir.join(as_string(&yaml, "file")?);
            Ok(AttachmentRecord {
                id: as_integer(&yaml, "id")?,
                issue_id: as_integer(&yaml, "issue_id")?,
                filename: as_string(&yaml, "filename")?,
                content_type: as_string_option(&yaml, "content_type")?,
                description: as_string_option(&yaml, "description")?.unwrap_or_default(),
                author: as_string(&yaml, "author")?,
                created_on: as_string(&yaml, "created_on")?,
                content: fs::read(&file_path)
                    .map_err(|err| format!("failed to read {}: {err}", file_path.display()))?,
            })
        })
        .collect()
}

fn load_project_scoped_records(
    path: PathBuf,
    key: &str,
) -> Result<Vec<ProjectScopedRecord>, String> {
    let yaml = read_yaml(&path)?;
    yaml[key]
        .as_vec()
        .ok_or_else(|| format!("{} has no {key} array", path.display()))?
        .iter()
        .map(|entry| {
            Ok(ProjectScopedRecord {
                id: as_integer(entry, "id")?,
                name: as_string(entry, "name")?,
                project_id: as_integer(entry, "project_id")?,
            })
        })
        .collect()
}

fn load_named_records(path: PathBuf, key: &str) -> Result<Vec<NamedRecord>, String> {
    let yaml = read_yaml(&path)?;
    yaml[key]
        .as_vec()
        .ok_or_else(|| format!("{} has no {key} array", path.display()))?
        .iter()
        .map(|entry| {
            Ok(NamedRecord {
                id: as_integer(entry, "id")?,
                name: as_string(entry, "name")?,
            })
        })
        .collect()
}

fn load_issue_statuses(path: PathBuf) -> Result<Vec<IssueStatusRecord>, String> {
    let yaml = read_yaml(&path)?;
    yaml["issue_statuses"]
        .as_vec()
        .ok_or_else(|| format!("{} has no issue_statuses array", path.display()))?
        .iter()
        .map(|entry| {
            Ok(IssueStatusRecord {
                id: as_integer(entry, "id")?,
                name: as_string(entry, "name")?,
                is_closed: as_bool(entry, "is_closed")?,
            })
        })
        .collect()
}

fn load_activities(path: PathBuf) -> Result<Vec<ActivityRecord>, String> {
    let yaml = read_yaml(&path)?;
    yaml["time_entity_activities"]
        .as_vec()
        .ok_or_else(|| format!("{} has no time_entity_activities array", path.display()))?
        .iter()
        .map(|entry| {
            Ok(ActivityRecord {
                id: as_integer(entry, "id")?,
                name: as_string(entry, "name")?,
                is_default: as_bool(entry, "is_default")?,
            })
        })
        .collect()
}

fn load_issues(dir: &Path) -> Result<Vec<IssueRecord>, String> {
    let mut paths = numbered_yaml_paths(dir)?;
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let yaml = read_yaml(&path)?;
            Ok(IssueRecord {
                id: as_integer(&yaml, "id")?,
                subject: as_string(&yaml, "subject")?,
                author_id: as_integer(&yaml, "author_id")?,
                created_on: as_string(&yaml, "created_on")?,
                updated_on: as_string(&yaml, "updated_on")?,
                project_id: as_integer(&yaml, "project_id")?,
                tracker_id: as_integer(&yaml, "tracker_id")?,
                status_id: as_integer(&yaml, "status_id")?,
                priority_id: as_integer(&yaml, "priority_id")?,
                assigned_to_id: as_integer_option(&yaml, "assigned_to_id")?,
                target_version_id: as_integer_option(&yaml, "target_version_id")?,
                start_date: as_string_option(&yaml, "start_date")?,
                due_date: as_string_option(&yaml, "due_date")?,
                done_ratio: as_integer(&yaml, "done_ratio")?,
                estimated_hours: as_f64_option(&yaml, "estimated_hours")?,
                category_id: as_integer_option(&yaml, "category_id")?,
                description: as_string(&yaml, "description")?,
                parent_id: as_integer_option(&yaml, "parent_id")?,
                custom_values: load_custom_values(&yaml)
                    .map_err(|err| format!("{}: {err}", path.display()))?,
            })
        })
        .collect()
}

fn load_custom_fields(path: PathBuf) -> Result<Vec<CustomFieldRecord>, String> {
    let yaml = read_yaml(&path)?;
    yaml["custom_fields"]
        .as_vec()
        .ok_or_else(|| format!("{} has no custom_fields array", path.display()))?
        .iter()
        .map(|field| {
            let customized_type =
                as_string_option(field, "customized_type")?.unwrap_or_else(|| "issue".to_string());
            let type_name = custom_field_type_name(&customized_type)?;
            Ok(CustomFieldRecord {
                id: as_integer(field, "id")?,
                type_name,
                name: as_string(field, "name")?,
                field_format: as_string(field, "field_format")?,
                multiple: field["multiple"].as_bool().unwrap_or(false),
                possible_values: as_string_list(field, "possible_values")?,
                enumerations: field["enumerations"]
                    .as_vec()
                    .map(|enumerations| {
                        enumerations
                            .iter()
                            .map(|enumeration| {
                                Ok(NamedRecord {
                                    id: as_integer(enumeration, "id")?,
                                    name: as_string(enumeration, "name")?,
                                })
                            })
                            .collect::<Result<Vec<_>, String>>()
                    })
                    .transpose()?
                    .unwrap_or_default(),
                // トラッカーで有効にするのはIssue用のフィールドだけである。
                tracker_ids: if type_name == "IssueCustomField" {
                    field["tracker_ids"]
                        .as_vec()
                        .ok_or_else(|| "missing array field: tracker_ids".to_string())?
                        .iter()
                        .map(|tracker_id| {
                            tracker_id
                                .as_i64()
                                .and_then(|id| u32::try_from(id).ok())
                                .ok_or_else(|| "tracker_ids must be u32 integers".to_string())
                        })
                        .collect::<Result<Vec<_>, String>>()?
                } else {
                    Vec::new()
                },
            })
        })
        .collect()
}

fn custom_field_type_name(customized_type: &str) -> Result<&'static str, String> {
    match customized_type {
        "issue" => Ok("IssueCustomField"),
        "user" => Ok("UserCustomField"),
        other => Err(format!("unsupported customized_type: {other}")),
    }
}

fn load_custom_values(yaml: &Yaml) -> Result<Vec<CustomValueRecord>, String> {
    let Some(entries) = yaml["custom_fields"].as_vec() else {
        return Ok(Vec::new());
    };
    entries
        .iter()
        .map(|entry| {
            let values = if entry["value"].as_vec().is_some() {
                as_string_list(entry, "value")?
            } else {
                vec![as_string_option(entry, "value")?.unwrap_or_default()]
            };
            Ok(CustomValueRecord {
                custom_field_id: as_integer(entry, "id")?,
                values,
            })
        })
        .collect()
}

fn load_journals(dir: &Path) -> Result<BTreeMap<u32, JournalRecord>, String> {
    let mut paths = numbered_yaml_paths(dir)?;
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let yaml = read_yaml(&path)?;
            let id = as_integer(&yaml, "id")?;
            Ok((
                id,
                JournalRecord {
                    id,
                    issue_id: as_integer(&yaml, "issue_id")?,
                    user: as_string(&yaml, "user")?,
                    updated_on: as_string(&yaml, "updated_on")?,
                    notes: as_string_option(&yaml, "notes")?.unwrap_or_default(),
                    details: yaml["details"]
                        .as_vec()
                        .ok_or_else(|| format!("{} has no details array", path.display()))?
                        .iter()
                        .map(|detail| {
                            Ok(JournalDetailRecord {
                                detail_type: as_string(detail, "type")?,
                                name: as_string(detail, "name")?,
                                old: as_string_option(detail, "old")?,
                                new: as_string_option(detail, "new")?,
                            })
                        })
                        .collect::<Result<Vec<_>, String>>()?,
                },
            ))
        })
        .collect()
}

fn numbered_yaml_paths(dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::read_dir(dir)
        .map_err(|err| format!("failed to read {}: {err}", dir.display()))?
        .map(|entry| {
            let path = entry
                .map_err(|err| format!("failed to read entry in {}: {err}", dir.display()))?
                .path();
            let id = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.parse::<u32>().ok())
                .ok_or_else(|| format!("expected numbered yaml file in {}", path.display()))?;
            Ok((id, path))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()
        .map(|paths| paths.into_values().collect())
}

fn read_yaml(path: &Path) -> Result<Yaml, String> {
    let yaml = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let docs = YamlLoader::load_from_str(&yaml)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
    docs.into_iter()
        .next()
        .ok_or_else(|| format!("{} is empty", path.display()))
}

fn as_integer<T: TryFrom<i64>>(yaml: &Yaml, key: &str) -> Result<T, String> {
    yaml[key]
        .as_i64()
        .ok_or_else(|| format!("missing integer field: {key}"))?
        .try_into()
        .map_err(|_| integer_out_of_range::<T>(key))
}

fn as_integer_option<T: TryFrom<i64>>(yaml: &Yaml, key: &str) -> Result<Option<T>, String> {
    yaml[key]
        .as_i64()
        .map(|value| value.try_into().map_err(|_| integer_out_of_range::<T>(key)))
        .transpose()
}

fn integer_out_of_range<T>(key: &str) -> String {
    format!(
        "integer field out of range for {}: {key}",
        std::any::type_name::<T>()
    )
}

fn as_f64_option(yaml: &Yaml, key: &str) -> Result<Option<f64>, String> {
    if yaml[key].is_badvalue() {
        return Ok(None);
    }
    yaml[key]
        .as_f64()
        .or_else(|| yaml[key].as_i64().map(|value| value as f64))
        .map(Some)
        .ok_or_else(|| format!("field is not a number: {key}"))
}

fn as_string(yaml: &Yaml, key: &str) -> Result<String, String> {
    yaml[key]
        .as_str()
        .map(ToString::to_string)
        .ok_or_else(|| format!("missing string field: {key}"))
}

fn as_string_option(yaml: &Yaml, key: &str) -> Result<Option<String>, String> {
    match &yaml[key] {
        Yaml::BadValue | Yaml::Null => Ok(None),
        Yaml::String(s) => Ok(Some(s.clone())),
        Yaml::Integer(i) => Ok(Some(i.to_string())),
        Yaml::Real(r) => Ok(Some(r.clone())),
        Yaml::Boolean(b) => Ok(Some(b.to_string())),
        _ => Err(format!("unsupported YAML value type for field: {key}")),
    }
}

fn as_string_list(yaml: &Yaml, key: &str) -> Result<Vec<String>, String> {
    let Some(items) = yaml[key].as_vec() else {
        return Ok(Vec::new());
    };
    items
        .iter()
        .map(|item| match item {
            Yaml::String(s) => Ok(s.clone()),
            Yaml::Integer(i) => Ok(i.to_string()),
            _ => Err(format!("unsupported YAML value type in list field: {key}")),
        })
        .collect()
}

fn as_bool(yaml: &Yaml, key: &str) -> Result<bool, String> {
    yaml[key]
        .as_bool()
        .ok_or_else(|| format!("missing boolean field: {key}"))
}

fn issue_tree_updates(issues: &[IssueRecord]) -> Vec<String> {
    let mut children_by_parent = BTreeMap::<u32, Vec<u32>>::new();
    for issue in issues {
        if let Some(parent_id) = issue.parent_id {
            children_by_parent
                .entry(parent_id)
                .or_default()
                .push(issue.id);
        }
    }
    for children in children_by_parent.values_mut() {
        children.sort();
    }
    let mut roots = issues
        .iter()
        .filter(|issue| issue.parent_id.is_none())
        .map(|issue| issue.id)
        .collect::<Vec<_>>();
    roots.sort();

    let mut updates = Vec::new();
    for root_id in roots {
        let mut cursor = 1;
        assign_nested_set(
            root_id,
            None,
            root_id,
            &children_by_parent,
            &mut cursor,
            &mut updates,
        );
    }
    updates
}

fn assign_nested_set(
    issue_id: u32,
    parent_id: Option<u32>,
    root_id: u32,
    children_by_parent: &BTreeMap<u32, Vec<u32>>,
    cursor: &mut i32,
    updates: &mut Vec<String>,
) {
    let lft = *cursor;
    *cursor += 1;
    if let Some(children) = children_by_parent.get(&issue_id) {
        for child_id in children {
            assign_nested_set(
                *child_id,
                Some(issue_id),
                root_id,
                children_by_parent,
                cursor,
                updates,
            );
        }
    }
    let rgt = *cursor;
    *cursor += 1;

    updates.push(format!(
        "UPDATE issues SET parent_id = {}, root_id = {}, lft = {}, rgt = {} WHERE id = {};",
        sql_option_u32(parent_id),
        root_id,
        lft,
        rgt,
        issue_id
    ));
}

fn push_values(sql: &mut String, values: impl IntoIterator<Item = String>) {
    for (index, value) in values.into_iter().enumerate() {
        if index > 0 {
            sql.push_str(",\n");
        }
        sql.push_str("  ");
        sql.push_str(&value);
    }
}

fn sql_string(value: &str) -> String {
    let mut quoted = String::from("'");
    for ch in value.chars() {
        match ch {
            '\'' => quoted.push_str("\\'"),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\0' => quoted.push_str("\\0"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('\'');
    quoted
}

/// 各要素を引用符で囲む。囲まないと、Redmineは`1`のような値を文字列でなく整数として読む。
fn yaml_string_list(values: &[String]) -> String {
    let mut yaml = String::from("---\n");
    for value in values {
        yaml.push_str(&format!("- '{}'\n", value.replace('\'', "''")));
    }
    yaml
}

fn sql_string_option(value: Option<&str>) -> String {
    value.map(sql_string).unwrap_or_else(|| "NULL".to_string())
}

fn sql_option_u32(value: Option<u32>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "NULL".to_string())
}

fn sql_option_f64(value: Option<f64>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "NULL".to_string())
}

fn sql_date_option(value: Option<&str>) -> String {
    value
        .map(|value| sql_string(&value.replace('/', "-")))
        .unwrap_or_else(|| "NULL".to_string())
}

fn sql_datetime(value: &str) -> String {
    sql_string(&format!("{} 00:00:00", value.replace('/', "-")))
}

fn bool_int(value: bool) -> i32 {
    if value { 1 } else { 0 }
}

fn db_activity_id(activity_id: u32) -> u32 {
    ACTIVITY_ID_OFFSET + activity_id
}

fn db_user_id(user_id: u32) -> u32 {
    user_id
}

fn project_identifier(name: &str) -> String {
    let mut out = String::new();
    let mut previous_dash = false;
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            previous_dash = false;
        } else if !previous_dash && !out.is_empty() {
            out.push('-');
            previous_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "redmine-tui-project".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_path(path: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
    }

    #[test]
    fn as_string_option_stringifies_integer_yaml_literals() {
        let yaml = YamlLoader::load_from_str("old: 1\nnew: 2")
            .unwrap()
            .remove(0);

        assert_eq!(
            as_string_option(&yaml, "old").unwrap(),
            Some("1".to_string())
        );
        assert_eq!(
            as_string_option(&yaml, "new").unwrap(),
            Some("2".to_string())
        );
    }

    #[test]
    fn as_string_option_returns_none_for_missing_key() {
        let yaml = YamlLoader::load_from_str("old: 1").unwrap().remove(0);

        assert_eq!(as_string_option(&yaml, "missing").unwrap(), None);
    }

    #[test]
    fn sql_string_escapes_quotes_backslashes_and_newlines() {
        assert_eq!(
            sql_string("it's \\ fine\nnext"),
            "'it\\'s \\\\ fine\\nnext'"
        );
    }

    #[test]
    fn seed_sql_uses_datas_issue_ids_and_relationships() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains("INSERT INTO issues"));
        assert!(sql.contains("(1, 1, 1, 'issue1'"));
        assert!(sql.contains("(3, 3, 1, 'issue1(長"));
        assert!(sql.contains(
            "UPDATE issues SET parent_id = 3, root_id = 3, lft = 2, rgt = 5 WHERE id = 1;"
        ));
        assert!(sql.contains(
            "UPDATE issues SET parent_id = 1, root_id = 3, lft = 3, rgt = 4 WHERE id = 4;"
        ));
        assert!(sql.contains(
            "UPDATE issues SET parent_id = 3, root_id = 3, lft = 6, rgt = 7 WHERE id = 2;"
        ));
    }

    #[test]
    fn seed_sql_includes_journals_and_details_from_datas() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains("INSERT INTO journals"));
        assert!(sql.contains("(1, 3, 'Issue', 1001, ''"));
        assert!(sql.contains("INSERT INTO journal_details"));
        assert!(sql.contains("'attr', 'status_id', '1', '2'"));
        assert!(sql.contains("'attr', 'due_date', '2026-02-16', '2026-02-17'"));
    }

    #[test]
    fn seed_sql_includes_attachments_from_datas() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains("INSERT INTO attachments"));
        assert!(sql.contains(
            "(1, 3, 'Issue', 'sample.png', '260205000000_sample.png', 1471702, 'image/png', '4da0fb3a9cbea6d0a5a41fa4f4f063a9c769e0326cc6ab5dbf80b9a8a3543ed7', 0, 1001, '2026-02-05 00:00:00', 'サンプル画像', '2026/02')"
        ));
    }

    #[test]
    fn seed_sql_includes_custom_fields_from_datas() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains(
            "(1, 'IssueCustomField', 'Reviewers', 'user', NULL, '', 0, 1, 1, 1, 0, 1, 1, 1)"
        ));
        assert!(sql.contains(
            "(3, 'IssueCustomField', 'Severity', 'list', '---\\n- \\'Low\\'\\n- \\'Medium\\'\\n- \\'High\\'\\n', '', 0, 1, 1, 3, 0, 1, 1, 0)"
        ));
        assert!(sql.contains("(10, 1)"));
        assert!(!sql.contains("(10, 2)"));
        assert!(sql.contains("(2, 7, 'Backend', 1, 2)"));
    }

    #[test]
    fn seed_sql_includes_custom_fields_of_other_customized_types_without_trackers() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains(
            "(11, 'UserCustomField', 'Department', 'string', NULL, '', 0, 1, 1, 11, 0, 1, 1, 0)"
        ));
        assert!(!sql.contains("(11, 1)"));
    }

    #[test]
    fn custom_fields_without_trackers_insert_no_tracker_rows() {
        let seed = SeedData {
            projects: vec![],
            users: vec![],
            trackers: vec![],
            statuses: vec![],
            priorities: vec![],
            versions: vec![],
            categories: vec![],
            activities: vec![],
            custom_fields: vec![CustomFieldRecord {
                id: 11,
                type_name: "UserCustomField",
                name: "Department".to_string(),
                field_format: "string".to_string(),
                multiple: false,
                possible_values: vec![],
                enumerations: vec![],
                tracker_ids: vec![],
            }],
            issues: vec![],
            journals: BTreeMap::new(),
            attachments: vec![],
        };
        let mut sql = String::new();

        seed.push_custom_fields_sql(&mut sql);

        assert!(sql.contains("INSERT INTO custom_fields "));
        assert!(!sql.contains("INSERT INTO custom_fields_trackers"));
    }

    #[test]
    fn seed_sql_includes_issue_custom_values_from_datas() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains("('Issue', 1, 1, '1001')"));
        assert!(sql.contains("('Issue', 1, 1, '1002')"));
        assert!(sql.contains("('Issue', 1, 9, 'first line\\nsecond line')"));
        assert!(sql.contains("('Issue', 3, 3, 'Low')"));
    }

    #[test]
    fn seed_sql_uses_datas_user_ids_as_redmine_user_ids() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains("(1001, 'redmine-tui-user1'"));
        assert!(sql.contains("(1002, 'redmine-tui-user2'"));
        assert!(sql.contains(", 1001, 0, '2026-01-01 00:00:00'"));
        assert!(!sql.contains("(2001, 'redmine-tui-user1'"));
    }

    #[test]
    fn seed_sql_enables_rest_api_and_inserts_admin_api_token() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.contains("('rest_api_enabled', '1'"));
        assert!(sql.contains("('login_required', '1'"));
        assert!(sql.contains("('rest_api_enabled', '1', CURRENT_TIMESTAMP)"));
        assert!(sql.contains("('login_required', '1', CURRENT_TIMESTAMP)"));
        assert!(sql.contains(
            "DELETE FROM settings WHERE name IN ('rest_api_enabled', 'login_required');"
        ));
        assert!(!sql.contains("ON DUPLICATE KEY UPDATE"));
        assert!(sql.contains(
            "DELETE FROM tokens WHERE action = 'api' AND value = '0123456789abcdef0123456789abcdef01234567';"
        ));
        assert!(sql.contains("(1, 'api', '0123456789abcdef0123456789abcdef01234567'"));
        assert!(sql.contains("'0123456789abcdef0123456789abcdef01234567'"));
    }

    #[test]
    fn seed_sql_and_mysql_command_force_utf8mb4() {
        let sql = load_seed_data_sql(
            &repo_path("datas"),
            &repo_path("docker/redmine/fresh_test_data.sql"),
        )
        .expect("seed SQL should be generated from repository fixtures");

        assert!(sql.starts_with("SET NAMES utf8mb4;\n"));
        assert!(mysql_shell_command().contains("--default-character-set=utf8mb4"));
    }
}
