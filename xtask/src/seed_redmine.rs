//! YAML fixture からローカル Redmine 用の初期化 SQL を生成し、Docker Compose 経由で適用する。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use fixture_data::{AttachmentRecord, CustomizedType, Fixtures, IssueRecord, Value};
use sha2::{Digest, Sha256};

pub(crate) const FIXTURE_DIR: &str = "datas";
const REDMINE_FILES_DIR: &str = "/usr/src/redmine/files";
const REDMINE_TUI_TEST_API_USER_ID: u32 = 1;
/// Redmineが作成する組み込みrole（Non member、Anonymous）のIDと重ならない値にする。
const FIXTURE_ROLE_ID: u32 = 3;
const FIXTURE_ROLE_PERMISSIONS: &str = "---\n- :view_issues\n- :add_issues\n- :edit_issues\n- :add_issue_notes\n- :edit_issue_notes\n- :edit_own_issue_notes\n- :view_time_entries\n- :log_time\n";
pub(crate) const REDMINE_TUI_TEST_API_KEY: &str = "0123456789abcdef0123456789abcdef01234567";

pub(crate) fn seed_redmine(args: Vec<String>) -> Result<(), String> {
    let mut dry_run = false;
    let mut datas_dir = PathBuf::from(FIXTURE_DIR);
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
    for attachment in &seed.fixtures.attachments {
        put_attachment_file(
            &compose_file,
            project_name.as_deref(),
            attachment,
            &seed.contents[&attachment.id],
        )?;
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
    content: &[u8],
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
            disk_directory(attachment),
            disk_filename(attachment)
        ))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to start docker compose attachment copy: {err}"))?;

    child
        .stdin
        .as_mut()
        .ok_or_else(|| "failed to open attachment copy stdin".to_string())?
        .write_all(content)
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

fn disk_directory(attachment: &AttachmentRecord) -> String {
    attachment.created_on.format("%Y/%m").to_string()
}

fn disk_filename(attachment: &AttachmentRecord) -> String {
    format!(
        "{}000000_{}",
        attachment.created_on.format("%y%m%d"),
        attachment.filename
    )
}

struct SeedData {
    fixtures: Fixtures,
    contents: BTreeMap<u32, Vec<u8>>,
}

impl SeedData {
    fn load(dir: &Path) -> Result<Self, String> {
        let fixtures = Fixtures::parse(
            |name| fs::read_to_string(dir.join(name)).map_err(|err| err.to_string()),
            &numbered_ids(&dir.join("issues"))?,
            &numbered_ids(&dir.join("journals"))?,
            &numbered_ids(&dir.join("attachments"))?,
        )
        .map_err(|err| format!("{}/{err}", dir.display()))?;
        let mut contents = BTreeMap::new();
        for attachment in &fixtures.attachments {
            let path = dir.join("attachment_files").join(&attachment.file);
            let content = fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))?;
            contents.insert(attachment.id, content);
        }
        Ok(Self { fixtures, contents })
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
            self.fixtures.users.iter().map(|user| {
                let login = sql_string(&format!("redmine-tui-{}", user.name));
                format!(
                    "({}, {}, '', {}, 'Fixture', 0, 1, '', NULL, {}, {}, 'User', 'only_my_events', '', 0)",
                    db_user_id(user.id),
                    login,
                    sql_string(&user.name),
                    sql_datetime("2026-01-01"),
                    sql_datetime("2026-01-01")
                )
            }),
        );
        sql.push_str(";\n\n");

        sql.push_str("INSERT INTO email_addresses (user_id, address, is_default, notify, created_on, updated_on) VALUES\n");
        push_values(
            sql,
            self.fixtures.users.iter().map(|user| {
                format!(
                    "({}, {}, 1, 1, {}, {})",
                    db_user_id(user.id),
                    sql_string(&format!("redmine-tui-{}@example.test", user.name)),
                    sql_datetime("2026-01-01"),
                    sql_datetime("2026-01-01")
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
                sql_datetime("2026-01-01"),
                sql_datetime("2026-01-01")
            )],
        );
        sql.push_str(";\n\n");
    }

    fn push_trackers_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO trackers (id, name, description, position, is_in_roadmap, fields_bits, default_status_id) VALUES\n");
        push_values(
            sql,
            self.fixtures
                .trackers
                .iter()
                .enumerate()
                .map(|(index, tracker)| {
                    format!(
                        "({}, {}, '', {}, 1, 0, {})",
                        tracker.id,
                        sql_string(&tracker.name),
                        index + 1,
                        self.fixtures
                            .statuses
                            .first()
                            .map(|status| status.id)
                            .unwrap_or(1)
                    )
                }),
        );
        sql.push_str(";\n\n");
    }

    fn push_issue_statuses_sql(&self, sql: &mut String) {
        sql.push_str("INSERT INTO issue_statuses (id, name, is_closed, position, default_done_ratio) VALUES\n");
        push_values(
            sql,
            self.fixtures
                .statuses
                .iter()
                .enumerate()
                .map(|(index, status)| {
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
        let priority_values =
            self.fixtures
                .priorities
                .iter()
                .enumerate()
                .map(|(index, priority)| {
                    format!(
                        "({}, {}, {}, {}, 'IssuePriority', 1, NULL, NULL, NULL)",
                        priority.id,
                        sql_string(&priority.name),
                        index + 1,
                        bool_int(index == 0)
                    )
                });
        let activity_values =
            self.fixtures
                .activities
                .iter()
                .enumerate()
                .map(|(index, activity)| {
                    format!(
                        "({}, {}, {}, {}, 'TimeEntryActivity', 1, NULL, NULL, NULL)",
                        activity.enumeration_id().expect("validated activity id"),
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
            self.fixtures.projects.iter().enumerate().map(|(index, project)| {
                format!(
                    "({}, {}, 'Seeded from redmine-tui datas fixtures.', '', 1, NULL, {}, {}, {}, 1, {}, {}, 0)",
                    project.id,
                    sql_string(&project.name),
                    sql_datetime("2026-01-01"),
                    sql_datetime("2026-01-01"),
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
            self.fixtures.projects.iter().flat_map(|project| {
                self.fixtures
                    .trackers
                    .iter()
                    .map(move |tracker| format!("({}, {})", project.id, tracker.id))
            }),
        );
        sql.push_str(";\n\n");

        sql.push_str("INSERT INTO enabled_modules (project_id, name) VALUES\n");
        push_values(
            sql,
            self.fixtures.projects.iter().flat_map(|project| {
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
            .fixtures
            .projects
            .iter()
            .flat_map(|project| {
                self.fixtures
                    .users
                    .iter()
                    .map(move |user| (project.id, user.id))
            })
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
                    sql_datetime("2026-01-01")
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
            self.fixtures.trackers.iter().flat_map(|tracker| {
                self.fixtures.statuses.iter().flat_map(move |old_status| {
                    self.fixtures
                        .statuses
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
        if self.fixtures.versions.is_empty() {
            return;
        }
        sql.push_str("INSERT INTO versions (id, project_id, name, description, effective_date, created_on, updated_on, wiki_page_title, status, sharing) VALUES\n");
        push_values(
            sql,
            self.fixtures.versions.iter().map(|version| {
                format!(
                    "({}, {}, {}, '', NULL, {}, {}, NULL, 'open', 'none')",
                    version.id,
                    version.project_id,
                    sql_string(&version.name),
                    sql_datetime("2026-01-01"),
                    sql_datetime("2026-01-01")
                )
            }),
        );
        sql.push_str(";\n\n");
    }

    fn push_categories_sql(&self, sql: &mut String) {
        if self.fixtures.categories.is_empty() {
            return;
        }
        sql.push_str(
            "INSERT INTO issue_categories (id, project_id, name, assigned_to_id) VALUES\n",
        );
        push_values(
            sql,
            self.fixtures.categories.iter().map(|category| {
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
        if self.fixtures.custom_fields.is_empty() {
            return;
        }
        sql.push_str("INSERT INTO custom_fields (id, type, name, field_format, possible_values, `regexp`, is_required, is_for_all, is_filter, position, searchable, editable, visible, multiple) VALUES\n");
        push_values(
            sql,
            self.fixtures
                .custom_fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    let possible_values = if field.possible_values.is_empty() {
                        "NULL".to_string()
                    } else {
                        sql_string(&yaml_string_list(&field.possible_values))
                    };
                    format!(
                        "({}, '{}', {}, {}, {}, '', {}, 1, 1, {}, 0, 1, 1, {})",
                        field.id,
                        match field.customized_type {
                            CustomizedType::Issue => "IssueCustomField",
                            CustomizedType::User => "UserCustomField",
                        },
                        sql_string(&field.name),
                        sql_string(&field.field_format),
                        possible_values,
                        bool_int(field.is_required),
                        index + 1,
                        bool_int(field.multiple)
                    )
                }),
        );
        sql.push_str(";\n\n");

        let tracker_values = self
            .fixtures
            .custom_fields
            .iter()
            .flat_map(|field| {
                field
                    .tracker_ids()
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
            .fixtures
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
            .fixtures
            .statuses
            .iter()
            .filter(|status| status.is_closed)
            .map(|status| status.id)
            .collect::<BTreeSet<_>>();

        sql.push_str("INSERT INTO issues (id, tracker_id, project_id, subject, description, due_date, category_id, status_id, assigned_to_id, priority_id, fixed_version_id, author_id, lock_version, created_on, updated_on, start_date, done_ratio, estimated_hours, parent_id, root_id, lft, rgt, is_private, closed_on) VALUES\n");
        push_values(
            sql,
            self.fixtures.issues.iter().map(|issue| {
                let closed_on = if closed_status_ids.contains(&issue.status_id) {
                    sql_datetime(issue.updated_on)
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
                    sql_date_option(issue.due_date),
                    sql_option_u32(issue.category_id),
                    issue.status_id,
                    sql_option_u32(issue.assigned_to_id),
                    issue.priority_id,
                    sql_option_u32(issue.target_version_id),
                    db_user_id(issue.author_id),
                    sql_datetime(issue.created_on),
                    sql_datetime(issue.updated_on),
                    sql_date_option(issue.start_date),
                    issue.done_ratio,
                    sql_option_f64(issue.estimated_hours),
                    issue.id,
                    closed_on
                )
            }),
        );
        sql.push_str(";\n\n");

        for update in issue_tree_updates(&self.fixtures.issues) {
            sql.push_str(&update);
            sql.push('\n');
        }
        sql.push('\n');
    }

    fn push_custom_values_sql(&self, sql: &mut String) {
        let values = self
            .fixtures
            .issues
            .iter()
            .flat_map(|issue| {
                issue.custom_values.iter().flat_map(move |custom_value| {
                    match &custom_value.value {
                        Value::Single(value) => std::slice::from_ref(value),
                        Value::Multiple(values) => values.as_slice(),
                    }
                    .iter()
                    .map(move |value| {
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
            .fixtures
            .users
            .iter()
            .map(|user| (user.name.as_str(), db_user_id(user.id)))
            .collect::<BTreeMap<_, _>>();

        let journals = self
            .fixtures
            .journals
            .iter()
            .map(|journal| {
                let user_id = user_ids_by_name[journal.user.as_str()];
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
                    sql_string(journal.notes.as_deref().unwrap_or_default()),
                    sql_datetime(journal.updated_on),
                    sql_datetime(journal.updated_on)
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
        if self.fixtures.attachments.is_empty() {
            return;
        }
        let user_ids_by_name = self
            .fixtures
            .users
            .iter()
            .map(|user| (user.name.as_str(), db_user_id(user.id)))
            .collect::<BTreeMap<_, _>>();

        sql.push_str("INSERT INTO attachments (id, container_id, container_type, filename, disk_filename, filesize, content_type, digest, downloads, author_id, created_on, description, disk_directory) VALUES\n");
        push_values(
            sql,
            self.fixtures.attachments.iter().map(|attachment| {
                let author_id = user_ids_by_name[attachment.author.as_str()];
                format!(
                    "({}, {}, 'Issue', {}, {}, {}, {}, {}, 0, {}, {}, {}, {})",
                    attachment.id,
                    attachment.issue_id,
                    sql_string(&attachment.filename),
                    sql_string(&disk_filename(attachment)),
                    self.contents[&attachment.id].len(),
                    sql_string_option(attachment.content_type.as_deref()),
                    sql_string(&sha256_hex(&self.contents[&attachment.id])),
                    author_id,
                    sql_datetime(attachment.created_on),
                    sql_string(attachment.description.as_deref().unwrap_or_default()),
                    sql_string(&disk_directory(attachment))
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

fn numbered_ids(dir: &Path) -> Result<Vec<u32>, String> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(dir).map_err(|err| format!("{}: {err}", dir.display()))? {
        let path = entry
            .map_err(|err| format!("{}: {err}", dir.display()))?
            .path();
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|id| path == dir.join(format!("{id}.yml")))
            .ok_or_else(|| format!("expected numbered yaml file: {}", path.display()))?;
        ids.push(id);
    }
    ids.sort_unstable();
    Ok(ids)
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

fn sql_date_option(value: Option<impl std::fmt::Display>) -> String {
    value
        .map(|value| sql_string(&value.to_string()))
        .unwrap_or_else(|| "NULL".to_string())
}

fn sql_datetime(value: impl std::fmt::Display) -> String {
    sql_string(&format!("{value} 00:00:00"))
}

fn bool_int(value: bool) -> i32 {
    if value { 1 } else { 0 }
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
    fn sql_string_escapes_quotes_backslashes_and_newlines() {
        assert_eq!(
            sql_string("it's \\ fine\nnext"),
            "'it\\'s \\\\ fine\\nnext'"
        );
    }

    #[test]
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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

    fn sample_custom_field(id: u32, name: &str) -> fixture_data::CustomFieldRecord {
        fixture_data::CustomFieldRecord {
            id,
            customized_type: CustomizedType::User,
            name: name.to_string(),
            field_format: "string".to_string(),
            multiple: false,
            is_required: false,
            possible_values: vec![],
            enumerations: vec![],
            tracker_ids: None,
        }
    }

    fn custom_fields_sql(custom_fields: Vec<fixture_data::CustomFieldRecord>) -> String {
        let seed = SeedData {
            contents: BTreeMap::new(),
            fixtures: Fixtures {
                projects: vec![],
                users: vec![],
                trackers: vec![],
                statuses: vec![],
                priorities: vec![],
                versions: vec![],
                categories: vec![],
                activities: vec![],
                custom_fields,
                issues: vec![],
                journals: vec![],
                attachments: vec![],
            },
        };
        let mut sql = String::new();
        seed.push_custom_fields_sql(&mut sql);
        sql
    }

    #[test]
    fn custom_fields_without_trackers_insert_no_tracker_rows() {
        let sql = custom_fields_sql(vec![sample_custom_field(11, "Department")]);

        assert!(sql.contains("INSERT INTO custom_fields "));
        assert!(!sql.contains("INSERT INTO custom_fields_trackers"));
    }

    #[test]
    fn custom_fields_sql_writes_is_required() {
        let sql = custom_fields_sql(vec![
            fixture_data::CustomFieldRecord {
                is_required: true,
                ..sample_custom_field(1, "Required")
            },
            sample_custom_field(2, "Optional"),
        ]);

        assert!(sql.contains(
            "(1, 'UserCustomField', 'Required', 'string', NULL, '', 1, 1, 1, 1, 0, 1, 1, 0)"
        ));
        assert!(sql.contains(
            "(2, 'UserCustomField', 'Optional', 'string', NULL, '', 0, 1, 1, 2, 0, 1, 1, 0)"
        ));
    }

    #[test]
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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
    #[ignore = "fixture consistency"]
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
