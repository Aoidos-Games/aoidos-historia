use super::*;

#[test]
fn distinguishes_local_builds_and_candidates() -> Result {
    let local = Options::parse(&[])?;
    assert_eq!(local.source, None);
    assert_eq!(local.output, None);
    let source = "a".repeat(64);
    let build = Options::parse(&["build", "--out", "中文 目录", "--source", &source])?;
    assert_eq!(build.source, Some(source.as_str()));
    assert_eq!(build.output, Some(Path::new("中文 目录")));
    Ok(())
}

#[test]
#[cfg(not(miri))]
fn directory_created_after_preflight_is_preserved() -> Result {
    let dir = Staging::create(&std::env::temp_dir(), "historia bundle")?;
    let ready = dir.path().join("ready");
    fs::create_dir(&ready)?;
    fs::write(ready.join("payload"), "ours")?;
    let out = dir.path().join("target");
    require_new(&out)?;
    fs::create_dir(&out)?;
    let error = publish(&ready, &out)
        .err()
        .ok_or("覆盖了另一方创建的空目录")?;
    assert!(error.to_string().contains("独占发布"), "{error}");
    assert!(fs::read_dir(&out)?.next().is_none());
    assert_eq!(fs::read_to_string(ready.join("payload"))?, "ours");
    Ok(())
}

#[test]
#[cfg(not(miri))]
fn concurrent_publication_keeps_one_complete_pair() -> Result {
    let dir = Staging::create(&std::env::temp_dir(), "historia bundle")?;
    let out = dir.path().join("target");
    let candidates = ["a", "b"];
    for id in candidates {
        let ready = dir.path().join(id);
        fs::create_dir(&ready)?;
        fs::write(ready.join("archive"), id)?;
        fs::write(ready.join("manifest"), id)?;
    }
    let start = std::sync::Barrier::new(2);
    let winner = std::thread::scope(|scope| -> Result<_> {
        let handles = candidates.map(|id| {
            let ready = dir.path().join(id);
            let (start, out) = (&start, &out);
            scope.spawn(move || {
                start.wait();
                publish(&ready, out).is_ok().then_some(id)
            })
        });
        let mut winner = None;
        for handle in handles {
            if let Some(id) = handle.join().map_err(|_| "发布线程异常退出")? {
                assert!(winner.replace(id).is_none());
            }
        }
        winner.ok_or_else(|| "两个交付目录都未提交".into())
    })?;
    assert_eq!(fs::read_to_string(out.join("archive"))?, winner);
    assert_eq!(fs::read_to_string(out.join("manifest"))?, winner);
    Ok(())
}

#[test]
fn rejects_missing_unknown_or_repeated_options() -> Result {
    for args in [
        &["--source"][..],
        &["--out", ""],
        &["--out", "--source"],
        &["--other", "x"],
        &["--out", "a", "--out", "b"],
        &["--source", "a", "--source", "b"],
    ] {
        let error = Options::parse(args).err().ok_or("打包接受了非法选项")?;
        assert!(error.to_string().contains(USAGE), "{args:?} {error}");
    }
    Ok(())
}

#[test]
#[cfg(not(miri))]
fn existing_output_is_never_replaced() -> Result {
    let dir = Staging::create(&std::env::temp_dir(), "historia bundle")?;
    let path = dir.path().join("out");
    require_new(&path)?;
    fs::write(&path, "keep")?;
    let error = require_new(&path).err().ok_or("应保留原输出")?;
    assert!(error.to_string().contains("已有输出"), "{error}");
    assert_eq!(fs::read_to_string(path)?, "keep");
    Ok(())
}
