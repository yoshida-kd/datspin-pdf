/* The part of the plugin that Zotero calls. What it does is in datspin.js. */
var DatspinPDF;

function install() {}
function uninstall() {}
async function startup({ id, rootURI }) {
	await Zotero.initializationPromise;
	const scope = { Zotero, Services, IOUtils, PathUtils, ChromeUtils };
	Services.scriptloader.loadSubScript(rootURI + "datspin.js", scope);
	DatspinPDF = scope.DatspinPDF;
	DatspinPDF.begin(id);
	for (const window of Zotero.getMainWindows()) onMainWindowLoad({ window });
}
function onMainWindowLoad({ window }) { window.MozXULElement.insertFTLIfNeeded("datspin-pdf.ftl"); }
function onMainWindowUnload({ window }) { window.document.querySelector('[href="datspin-pdf.ftl"]')?.remove(); }
function shutdown(_, reason) {
	if (reason === 2) return; // APP_SHUTDOWN: all of it goes with Zotero
	DatspinPDF?.end();
	for (const window of Zotero.getMainWindows()) onMainWindowUnload({ window });
	DatspinPDF = undefined;
}
