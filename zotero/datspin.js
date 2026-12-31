/* The PDF as it came stays as it is. What is marked is a copy of it, a second attachment of the same item, which has the
   tag TAG and is related to the first. The copy is a common PDF: Zotero stores and syncs it as any other. */
var DatspinPDF = {
	TAG: "Datspin PDF",
	TAG_OLD: "Saiten PDF",		// copies made before the program had this name
	PREF: "extensions.datspin-pdf.app",
	id: null,
	menu: null,
	busy: new Map(),

	begin(id) {
		this.id = id;
		this.menu = Zotero.MenuManager.registerMenu({
			menuID: "datspin-pdf-item",
			pluginID: id,
			target: "main/library/item",
			menus: [
				{
					menuType: "menuitem",
					l10nID: "datspin-pdf-mark",
					onShowing: (_, context) => context.setVisible(this.choice(context.items).length > 0),
					onCommand: (_, context) => this.run(context.items),
				},
			],
		});
	},
	end() {
		if (this.menu) Zotero.MenuManager.unregisterMenu(this.menu);
		this.menu = null;
	},

	isCopy(item) { return item.isPDFAttachment() && (item.hasTag(this.TAG) || item.hasTag(this.TAG_OLD)); },
	/** Of what is selected: the PDFs meant, as they came or as copies. Of an item its first PDF that is no copy. */
	choice(items) {
		const out = new Set();
		for (const item of items || []) {
			if (item.isPDFAttachment?.()) out.add(item);
			else if (item.isRegularItem?.()) {
				const all = Zotero.Items.get(item.getAttachments()).filter((a) => a.isPDFAttachment());
				all.sort((a, b) => (a.dateAdded < b.dateAdded ? -1 : a.dateAdded > b.dateAdded ? 1 : a.id - b.id));
				const one = all.find((a) => !this.isCopy(a)) || all[0];
				if (one) out.add(one);
			}
		}
		return [...out];
	},
	/** The copy of a PDF that is there already. */
	copyOf(item) {
		const near = item.parentItem ? Zotero.Items.get(item.parentItem.getAttachments()) : [];
		return near.find((a) => this.isCopy(a) && !a.deleted && a.relatedItems.includes(item.key)) || null;
	},
	/** The copy of a PDF, made when there is none. Marks made in Zotero itself go into it. */
	async copy(item) {
		if (this.isCopy(item)) return item;
		// two clicks make one copy
		if (this.busy.has(item.id)) return this.busy.get(item.id);
		const work = (async () => {
			const old = this.copyOf(item);
			if (old) return old;
			const words = new Localization(["datspin-pdf.ftl"]);
			if (!(await item.getFilePathAsync())) throw new Error(await words.formatValue("datspin-pdf-missing"));
			const [ending, title] = await words.formatValues(["datspin-pdf-ending", "datspin-pdf-title"]);
			const name = item.attachmentFilename.replace(/\.pdf$/i, "") + ending;
			const dir = await IOUtils.createUniqueDirectory(PathUtils.tempDir, "datspin-pdf");
			try {
				const file = PathUtils.join(dir, "copy.pdf");
				await Zotero.PDFWorker.export(item.id, file, true);
				const copy = await Zotero.Attachments.importFromFile({
					file,
					fileBaseName: name,
					title,
					contentType: "application/pdf",
					...(item.parentItemID ? { parentItemID: item.parentItemID } : { libraryID: item.libraryID, collections: item.getCollections() }),
				});
				copy.addTag(this.TAG);
				copy.addRelatedItem(item);
				await copy.saveTx();
				item.addRelatedItem(copy);
				await item.saveTx({ skipDateModifiedUpdate: true });
				return copy;
			}
			finally { await IOUtils.remove(dir, { recursive: true, ignoreAbsent: true }); }
		})();
		this.busy.set(item.id, work);
		try { return await work; }
		finally { this.busy.delete(item.id); }
	},

	/** Where the program is: what was chosen, or where its installer puts it. */
	async app() {
		const l = [Zotero.Prefs.get(this.PREF, true)];
		if (Zotero.isWin) {
			const home = Services.env.get("LOCALAPPDATA");
			if (home) l.push(PathUtils.join(home, "Datspin PDF", "datspin-pdf.exe"), PathUtils.join(home, "Microsoft", "WindowsApps", "datspin-pdf.exe"));
		}
		else l.push("/usr/bin/datspin-pdf");
		for (const p of l) if (p && (await IOUtils.exists(p).catch(() => false))) return p;
		return null;
	},
	async askApp() {
		const { FilePicker } = ChromeUtils.importESModule("chrome://zotero/content/modules/filePicker.mjs");
		const words = new Localization(["datspin-pdf.ftl"]);
		const fp = new FilePicker();
		fp.init(Zotero.getMainWindow(), await words.formatValue("datspin-pdf-where"), fp.modeOpen);
		fp.appendFilters(fp.filterApps);
		if ((await fp.show()) !== fp.returnOK) return null;
		Zotero.Prefs.set(this.PREF, fp.file, true);
		return fp.file;
	},
	/** Marks are written into the file: Zotero looks at it again and syncs it, as with any file it opened. */
	async open(copy, app) {
		Zotero.launchFileWithApplication(await copy.getFilePathAsync(), app);
		await Zotero.Notifier.trigger("open", "file", copy.id);
	},
	async run(items) {
		try {
			const app = (await this.app()) || (await this.askApp());
			if (!app) return;
			for (const item of this.choice(items)) await this.open(await this.copy(item), app);
		}
		catch (e) {
			Zotero.logError(e);
			Services.prompt.alert(Zotero.getMainWindow(), "Datspin PDF", e.message);
		}
	},
};
