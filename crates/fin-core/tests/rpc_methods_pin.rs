//! Pin (#230, Task 2): `RPC_METHODS` before it is generated from the contract. Deleted once the
//! registry drift gate and finisherd's drift tests hold the generated table.

use fin_core::events::names;

/// `names_rpc.rs`'s entries on 2026-11-23. Compared as a set: lookup is by value, and the hand
/// list had one entry out of order (`media.listen`) that the generated, sorted list corrects.
const PINNED: &str = "\
    agent.account.confirm agent.approval.answer agent.approval.list agent.approval.wait \
    agent.context agent.guide agent.hooks.list agent.key.list agent.key.remove agent.key.set \
    agent.local.remove agent.local.set agent.local.show agent.local.test agent.note \
    agent.project.trust agent.providers agent.rules.add agent.rules.list agent.rules.remove \
    agent.savedPrompt.list agent.savedPrompt.run agent.self agent.self.try agent.session.delete \
    agent.session.end agent.session.get agent.session.interrupt agent.session.list \
    agent.session.prompt agent.session.resume agent.session.rollback agent.session.start \
    agent.session.steer agent.session.wait agent.watch asset.probe asset.reprobe \
    auth.audit.list auth.audit.purge auth.credential.list auth.credential.mint \
    auth.credential.revoke auth.credential.rotateMaster auth.device.list auth.device.rename \
    auth.device.revoke auth.devices.watch auth.pair.approve auth.pair.offer auth.pair.pending \
    auth.pair.reject auth.prove auth.revokeSelf auth.ticket auth.whoami branch.create \
    branch.list branch.set console.challenge diagnostics.consent diagnostics.export \
    diagnostics.project diagnostics.purge diagnostics.record diagnostics.status env.adopt \
    env.describe env.name env.reset env.rotateIdentity eval.audio eval.frame fonts.catalog \
    fonts.fetch fonts.plan fonts.status fonts.url history.checkpoint history.cherryPick \
    history.drop history.log history.merge history.redo history.revert history.undo jobs.cancel \
    jobs.get jobs.list jobs.pause jobs.resume jobs.submit jobs.wait jobs.watch jobs.workers \
    library.add library.file library.files library.list library.lookup library.remove \
    library.scan library.search library.set library.status library.watch media.cache.gc \
    media.cache.status media.capabilities media.listen media.frames media.look \
    media.matte.encode media.pcm media.previewFrames media.probeDeep media.proxy \
    media.proxy.status media.render media.svgVerdict media.templates media.thumbs media.url \
    media.waveform models.fetch models.list models.rm models.watch ops.subscribe \
    patches.subscribe plugin.command.run plugin.commands plugin.content.get plugin.disable \
    plugin.discard plugin.enable plugin.info plugin.install plugin.list plugin.plan \
    plugin.remove plugin.search plugin.suggest project.acknowledgeRewind \
    project.acknowledgeSalvage project.close project.compact project.create project.events \
    project.list project.open project.rebuild project.recover project.status project.takeover \
    project.verify registry.add registry.forget registry.list registry.refresh registry.remove \
    registry.status review.close review.comment review.decide review.get review.list \
    review.merge review.policy review.policy.get review.refresh review.request review.watch \
    server.hello server.status server.stop settings.write snapshot.get \
    training.closedTargets.get training.closedTargets.set tx.commit tx.get other";

#[test]
fn rpc_methods_pin() {
    let mut pinned: Vec<&str> = PINNED.split_whitespace().collect();
    let mut entries = names::RPC_METHODS.entries().to_vec();
    pinned.sort_unstable();
    entries.sort_unstable();
    assert_eq!(entries, pinned);
}
