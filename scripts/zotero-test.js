/* Run inside Zotero by scripts/zotero.sh test. */
function install() {} function uninstall() {} function shutdown() {} function onMainWindowLoad() {} function onMainWindowUnload() {}
async function startup() {
	await Zotero.uiReadyPromise;
	const dir = Services.prefs.getStringPref("tester.dir");
	const out = [];
	const ok = (what, is, more = "") => out.push(`${is ? "ok" : "FAILED"} ${what} ${more}`);
	const wait = (ms) => new Promise((r) => Zotero.getMainWindow().setTimeout(r, ms));
	try {
		for (let i = 0; i < 50 && !Zotero.Plugins.getAllPluginIDs?.().includes?.("datspin-pdf@yoshida-kd.github.io") && i < 20; i++) await wait(200);
		await wait(1500);
		out.push("Zotero " + Zotero.version + " " + Zotero.locale);
		const paper = new Zotero.Item("journalArticle");
		paper.setField("title", "見本の論文"); paper.setField("date", "2020");
		paper.setCreators([{ creatorType: "author", lastName: "山田", firstName: "太郎" }]);
		await paper.saveTx();
		const pdf = await Zotero.Attachments.importFromFile({ file: dir + "/in.pdf", parentItemID: paper.id, fileBaseName: "山田 - 2020 - 見本の論文" });
		const before = await IOUtils.computeHexDigest(await pdf.getFilePathAsync(), "sha256");
		// a mark made in Zotero itself
		const a = new Zotero.Item("annotation");
		a.libraryID = pdf.libraryID; a.parentID = pdf.id; a.annotationType = "highlight"; a.annotationText = "x"; a.annotationColor = "#ffd400"; a.annotationPageLabel = "1"; a.annotationSortIndex = "00000|000000|00000";
		a.annotationPosition = JSON.stringify({ pageIndex: 0, rects: [[100, 600, 200, 612]] });
		await a.saveTx();
		// by the menu, as a person does
		const win = Zotero.getMainWindow(), pane = win.ZoteroPane;
		await pane.selectItem(paper.id);
		const menu = win.document.getElementById("zotero-itemmenu");
		await pane.onItemsContextMenuOpen({ target: null }, 200, 200);
		await wait(1200);
		const knob = [...menu.querySelectorAll("menuitem")].find((m) => /Datspin/.test(m.getAttribute("label") || m.label || ""));
		ok("the menu has it", !!knob && !knob.hidden, knob && knob.getAttribute("label"));
		knob?.doCommand();
		menu.hidePopup();
		for (let i = 0; i < 60 && !(await IOUtils.exists(dir + "/called")); i++) await wait(250);
		await wait(500);
		const all = Zotero.Items.get(paper.getAttachments());
		ok("two attachments", all.length === 2, all.map((x) => x.attachmentFilename + " | " + x.getField("title")).join(" ; "));
		const copy = all.find((x) => x.hasTag("Datspin PDF"));
		ok("related", copy.relatedItems.includes(pdf.key) && pdf.relatedItems.includes(copy.key));
		ok("the first is untouched", before === (await IOUtils.computeHexDigest(await pdf.getFilePathAsync(), "sha256")));
		const path = await copy.getFilePathAsync();
		ok("the program got the copy", (await IOUtils.readUTF8(dir + "/called")).trim() === path, path);
		await IOUtils.copy(path, dir + "/copy.pdf");
		ok("Zotero opens the first by itself", (await paper.getBestAttachment()).id === pdf.id);
		// again: the same copy, whatever is selected; two at once make one
		for (const it of [paper, pdf, copy]) {
			await pane.selectItem(it.id);
			await pane.onItemsContextMenuOpen({ target: null }, 200, 200);
			await wait(700);
			const k = [...menu.querySelectorAll("menuitem")].find((m) => /Datspin/.test(m.getAttribute("label") || ""));
			k?.doCommand(); k?.doCommand();
			menu.hidePopup();
			await wait(900);
		}
		ok("still two attachments", paper.getAttachments().length === 2, String(paper.getAttachments().length));
		ok("always the copy", new Set((await IOUtils.readUTF8(dir + "/called")).trim().split("\n")).size === 1);
		// renaming by new data leaves the copy's name
		paper.setField("title", "変えた題名"); await paper.saveTx(); await wait(1500);
		ok("names after a change", /（書き込み）|\(marked\)/.test(copy.attachmentFilename) && pdf.attachmentFilename !== copy.attachmentFilename, pdf.attachmentFilename + " ; " + copy.attachmentFilename);
		// changed from outside, as Datspin PDF does (a new file in its place): is it seen?
		await IOUtils.copy(dir + "/in.pdf", path + ".new"); await IOUtils.move(path + ".new", path);
		ok("found again after it was replaced", (await copy.getFilePathAsync()) === path);
		// a note: nothing for us
		const note = new Zotero.Item("note"); note.setNote("n"); await note.saveTx();
		await pane.selectItem(note.id);
		await pane.onItemsContextMenuOpen({ target: null }, 200, 200); await wait(700);
		const n = [...menu.querySelectorAll("menuitem")].find((m) => /Datspin/.test(m.getAttribute("label") || ""));
		ok("not on a note", !n || n.hidden);
		menu.hidePopup();
		// a PDF without an item over it
		const lone = await Zotero.Attachments.importFromFile({ file: dir + "/in.pdf", libraryID: Zotero.Libraries.userLibraryID });
		await pane.selectItem(lone.id);
		await pane.onItemsContextMenuOpen({ target: null }, 200, 200); await wait(700);
		[...menu.querySelectorAll("menuitem")].find((m) => /Datspin/.test(m.getAttribute("label") || ""))?.doCommand(); menu.hidePopup(); await wait(2500);
		const l = lone.relatedItems; ok("a lone PDF gets a copy", l.length === 1);
		out.push("done");
		// for the program itself (zotero.sh test, second part): Zotero stays until it is told to go
		if (Services.prefs.getBoolPref("tester.stay", false)) {
			paper.setField("citationKey", "yamada2020"); await paper.saveTx();
			const b = new Zotero.Item("annotation");
			b.libraryID = pdf.libraryID; b.parentID = pdf.id; b.annotationType = "underline"; b.annotationText = "あとで引いた線"; b.annotationComment = "大事"; b.annotationColor = "#ff6666"; b.annotationPageLabel = "1"; b.annotationSortIndex = "00000|000100|00100";
			b.annotationPosition = JSON.stringify({ pageIndex: 0, rects: [[100, 500, 300, 512]] });
			await b.saveTx();
			await wait(2500); // it renames the first one
			await IOUtils.writeUTF8(dir + "/paths", [await pdf.getFilePathAsync(), await copy.getFilePathAsync()].join("\n") + "\n");
			for (let i = 0; i < 600 && !(await IOUtils.exists(dir + "/go")); i++) await wait(200);
		}
	}
	catch (e) { out.push("FAILED " + e + "\n" + e.stack); }
	await IOUtils.writeUTF8(dir + "/result", out.join("\n") + "\n");
	Services.startup.quit(Services.startup.eForceQuit);
}
