use super::*;
use uuid::Uuid;

struct Fixture {
    root: tempfile::TempDir,
    source: PathBuf,
    desktop: PathBuf,
    org: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("managed");
        let desktop = root.path().join("Desktop");
        fs::create_dir_all(source.join("projects/project"))?;
        fs::create_dir(&desktop)?;
        let org = desktop
            .join(INDEX)
            .join(Uuid::new_v4().to_string())
            .join(Uuid::new_v4().to_string());
        Ok(Self {
            root,
            source,
            desktop,
            org,
        })
    }

    fn turn(&self, id: &str, text: &str) -> String {
        format!(
            "{}\n",
            json!({"type":"user","cwd":self.root.path(),"sessionId":id,"message":{"role":"user","content":text}})
        )
    }

    fn chat(&self, id: &str, managed: bool) -> PathBuf {
        let profile = if managed {
            self.source.clone()
        } else {
            self.desktop.join("code")
        };
        profile.join("projects/project").join(format!("{id}.jsonl"))
    }

    fn item(&self, state: &str) -> Result<chats::sync::Item> {
        let id = Uuid::new_v4().to_string();
        fs::write(self.chat(&id, true), self.turn(&id, "First turn"))?;
        Ok(chats::sync::Item {
            id,
            title: "Local chat".into(),
            state: state.into(),
            source: "A".into(),
            target: "B".into(),
            at: 0,
        })
    }

    fn batch<'a>(&'a self, previous: &'a HashMap<String, String>, apply: bool) -> Batch<'a> {
        Batch {
            finder_config: None,
            source: &self.source,
            desktop: &self.desktop,
            org: &self.org,
            previous,
            apply,
        }
    }

    fn put_card(&self, org: &Path, item: &chats::sync::Item, extra: Value) -> Result<PathBuf> {
        let local = format!("local_{}", Uuid::new_v4());
        let mut card = json!({"recordKind":"ccd","sessionId":local,"cliSessionId":item.id,"cwd":self.root.path(),"title":"Existing title"});
        card.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        fs::create_dir_all(org)?;
        let file = org.join(format!("{local}.json"));
        fs::write(&file, serde_json::to_vec(&card)?)?;
        Ok(file)
    }
}

#[test]
fn publishes_only_eligible_histories_and_fast_forwards_without_replacing_native_cards() -> Result<()>
{
    let f = Fixture::new()?;
    let items = [
        "copied", "current", "updated", "archived", "deleted", "conflict", "pending",
    ]
    .map(|s| f.item(s))
    .into_iter()
    .collect::<Result<Vec<_>>>()?;
    let first = &items[0].id;
    let behind = &items[1].id;
    let mut previous = HashMap::new();
    let clone_items = || {
        items.iter().map(|i| chats::sync::Item {
            id: i.id.clone(),
            title: i.title.clone(),
            source: i.source.clone(),
            target: i.target.clone(),
            state: i.state.clone(),
            at: i.at,
        })
    };
    let run = |apply: bool, previous: &mut HashMap<String, String>| {
        f.batch(&previous.clone(), apply).run(
            clone_items(),
            |id| Ok(id != items[2].id),
            |id, local| {
                previous.insert(id.to_owned(), local.to_owned());
                Ok(())
            },
        )
    };
    let plan = run(false, &mut previous)?;
    assert_eq!((plan.ready, plan.changed, plan.skipped.len()), (2, 2, 5));
    assert!(previous.is_empty() && !f.org.exists() && !f.desktop.join("code").exists());
    assert_eq!(run(true, &mut previous)?.changed, 2);
    let card = f.org.join(format!("local_{first}.json"));
    let bytes = fs::read(&card)?;
    let value: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(value.as_object().unwrap().len(), 12);
    assert_eq!(value["permissionMode"], "default");
    assert_eq!(value["cliSessionId"], first.as_str());
    assert_eq!(value["title"], "Local chat");
    assert_eq!(
        fs::read(f.chat(first, true))?,
        fs::read(f.chat(first, false))?
    );
    assert_eq!(previous.len(), 2);
    assert_eq!(run(true, &mut previous)?.changed, 0);
    let append = |dest, id: &str, text| -> Result<()> {
        fs::OpenOptions::new()
            .append(true)
            .open(f.chat(id, dest))?
            .write_all(f.turn(id, text).as_bytes())?;
        Ok(())
    };
    append(true, first, "New on another account")?;
    append(false, behind, "New in Desktop")?;
    let native_newer = fs::read(f.chat(behind, false))?;
    assert_eq!(run(false, &mut previous)?.changed, 1);
    assert_eq!(run(true, &mut previous)?.changed, 1);
    assert_eq!(fs::read(&card)?, bytes);
    assert_eq!(
        fs::read(f.chat(first, true))?,
        fs::read(f.chat(first, false))?
    );
    assert_eq!(fs::read(f.chat(behind, false))?, native_newer);
    append(true, behind, "Diverged")?;
    let skipped = run(true, &mut previous)?.skipped;
    assert!(skipped
        .iter()
        .any(|s| s.id == *behind && s.reason == "conflict"));
    assert_eq!(fs::read(f.chat(behind, false))?, native_newer);
    Ok(())
}

#[test]
fn shutdown_cost_records_do_not_trigger_a_restart_but_follow_new_messages() -> Result<()> {
    for cost_at_end in [true, false] {
        let f = Fixture::new()?;
        let id = Uuid::new_v4().to_string();
        let item = || chats::sync::Item {
            id: id.clone(),
            title: "Local chat".into(),
            state: "current".into(),
            source: "A".into(),
            target: "B".into(),
            at: 0,
        };
        let turn = |uuid: Uuid, parent: Option<Uuid>, role: &str, text: &str| {
            format!(
                "{}\n",
                json!({"type":role,"uuid":uuid.to_string(),"parentUuid":parent.map(|p| p.to_string()),
                    "sessionId":id,"cwd":f.root.path(),"message":{"role":role,"content":text}})
            )
        };
        let first_id = Uuid::new_v4();
        let reply_id = Uuid::new_v4();
        let first = turn(first_id, None, "user", "First question");
        let reply = turn(reply_id, Some(first_id), "assistant", "First reply");
        let cost = format!(
            "{}\n",
            json!({"type":"cost-state","sessionId":id,"totalCostUSD":0.12,"samples":[1,2]})
        );
        let native = f.chat(&id, false);
        fs::create_dir_all(native.parent().unwrap())?;
        let existing = format!("{first}{reply}");
        fs::write(&native, &existing)?;
        let card = f.put_card(&f.org, &item(), json!({"customTitle":"My title"}))?;
        let card_bytes = fs::read(&card)?;
        let receipt = HashMap::from([(id.clone(), local_stem(&card).unwrap().to_owned())]);
        let run = |apply| {
            f.batch(&receipt, apply)
                .run([item()].into_iter(), |_| Ok(true), |_, _| Ok(()))
        };
        let managed = f.chat(&id, true);
        let with_cost = if cost_at_end {
            format!("{first}{reply}{cost}")
        } else {
            format!("{first}{cost}{reply}")
        };
        fs::write(&managed, &with_cost)?;
        let native_meta = fs::metadata(&native)?;
        for _ in 0..2 {
            let plan = run(false)?;
            assert_eq!((plan.ready, plan.changed, plan.skipped.len()), (1, 0, 0));
            assert_eq!(fs::read_to_string(&native)?, existing);
            assert!(chats::unchanged(&native_meta, &fs::metadata(&native)?));
            assert_eq!(fs::read(&card)?, card_bytes);
        }

        let follow_up = turn(Uuid::new_v4(), Some(reply_id), "user", "Follow-up");
        let canonical = format!("{with_cost}{follow_up}");
        fs::write(&managed, &canonical)?;
        let plan = run(false)?;
        assert_eq!((plan.ready, plan.changed, plan.skipped.len()), (1, 1, 0));
        assert_eq!(fs::read_to_string(&native)?, existing);
        let applied = run(true)?;
        assert_eq!(
            (applied.ready, applied.changed, applied.skipped.len()),
            (1, 1, 0)
        );
        assert_eq!(fs::read_to_string(&native)?, canonical);
        assert_eq!(fs::read(&card)?, card_bytes);
        assert_eq!(run(false)?.changed, 0);
    }
    Ok(())
}

#[test]
fn preserves_hidden_foreign_and_ambiguous_records_and_remembers_existing_native_ids() -> Result<()>
{
    let f = Fixture::new()?;
    let mut previous = HashMap::new();
    for (extra, reason) in [
        (json!({"isArchived":true}), "archived"),
        (json!({"isRunning":true}), BUSY),
        (json!({"overflowCliSessionIds":["more"]}), CONFLICT),
        (json!({"recordKind":"cowork"}), CONFLICT),
    ] {
        let item = f.item("current")?;
        let path = f.put_card(&f.org, &item, extra)?;
        let content = fs::read(&path)?;
        let report = f.batch(&previous, true).run(
            [item].into_iter(),
            |_| Ok(true),
            |_, _| unreachable!(),
        )?;
        assert_eq!(report.skipped[0].reason, reason);
        assert_eq!(fs::read(&path)?, content);
    }
    let item = f.item("copied")?;
    f.put_card(
        &f.org.parent().unwrap().join(Uuid::new_v4().to_string()),
        &item,
        json!({}),
    )?;
    assert_eq!(
        f.batch(&previous, true)
            .run([item].into_iter(), |_| Ok(true), |_, _| unreachable!())?
            .skipped[0]
            .reason,
        CONFLICT
    );
    let item = f.item("copied")?;
    fs::write(f.org.join(format!("deleted_local_{}", item.id)), "")?;
    assert_eq!(
        f.batch(&previous, true)
            .run([item].into_iter(), |_| Ok(true), |_, _| unreachable!())?
            .skipped[0]
            .reason,
        "deleted"
    );
    let item = f.item("copied")?;
    let path = f.put_card(&f.org, &item, json!({"customTitle":"preserve"}))?;
    let content = fs::read(&path)?;
    fs::create_dir_all(f.chat(&item.id, false).parent().unwrap())?;
    fs::copy(f.chat(&item.id, true), f.chat(&item.id, false))?;
    let id = item.id.clone();
    let report = f.batch(&previous.clone(), false).run(
        [item].into_iter(),
        |_| Ok(true),
        |i, local| {
            previous.insert(i.to_owned(), local.to_owned());
            Ok(())
        },
    )?;
    assert_eq!((report.ready, report.changed), (1, 0));
    assert_eq!(previous[&id], local_stem(&path).unwrap());
    assert_eq!(fs::read(&path)?, content);
    fs::remove_file(&path)?;
    let mut removed = f.item("current")?;
    removed.id = id.clone();
    let report =
        f.batch(&previous, true)
            .run([removed].into_iter(), |_| Ok(true), |_, _| unreachable!())?;
    assert_eq!(report.skipped[0].reason, "deleted");
    assert!(!f.org.join(format!("local_{id}.json")).exists());
    Ok(())
}

#[test]
fn account_or_process_change_aborts_before_a_card_is_visible() -> Result<()> {
    let f = Fixture::new()?;
    let item = f.item("copied")?;
    let id = item.id.clone();
    let mut calls = 0;
    let attempt = f.batch(&HashMap::new(), true).run(
        [item].into_iter(),
        |_| {
            calls += 1;
            ensure!(calls < 3, "Target changed");
            Ok(true)
        },
        |_, _| unreachable!(),
    );
    assert!(attempt.err().is_some_and(|e| e.is::<VerificationFailed>()));
    assert!(!f.org.exists() && !f.chat(&id, false).exists());
    Ok(())
}

#[test]
fn a_collision_created_after_inventory_cannot_publish_a_sidebar_card() -> Result<()> {
    let f = Fixture::new()?;
    let item = f.item("copied")?;
    let id = item.id.clone();
    let mut calls = 0;
    let foreign = f.desktop.join("code/projects/other");
    let result = f.batch(&HashMap::new(), true).run(
        [item].into_iter(),
        |_| {
            calls += 1;
            if calls == 3 {
                fs::create_dir_all(&foreign)?;
                fs::write(foreign.join(format!("{id}.jsonl")), "concurrent file")?;
            }
            Ok(true)
        },
        |_, _| unreachable!(),
    )?;
    assert_eq!(result.skipped[0].reason, CONFLICT);
    assert!(!f.org.exists() && !f.chat(&id, false).exists());
    assert_eq!(
        fs::read(foreign.join(format!("{id}.jsonl")))?,
        b"concurrent file"
    );
    Ok(())
}
