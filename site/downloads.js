const repository = "https://github.com/Jordessey/SCTA";
const releasesApi = "https://api.github.com/repos/Jordessey/SCTA/releases?per_page=30";
const windowsPackages = new Map([
  ["SCTA-Setup-windows-x64.exe", "Download Windows installer"],
  ["SCTA-windows-x64.zip", "Download portable ZIP"],
]);

async function showWindowsDownloads() {
  const status = document.querySelector("#release-status");
  const releasePage = document.querySelector("#release-page");
  const downloads = document.querySelector("#release-assets");

  try {
    const response = await fetch(releasesApi, {
      signal: AbortSignal.timeout(8000),
    });
    if (!response.ok) {
      throw new Error("GitHub Releases could not be loaded");
    }

    const releases = (await response.json()).filter((release) =>
      !release.draft && release.assets.some((asset) =>
        asset.state === "uploaded" && windowsPackages.has(asset.name)
      )
    );
    const release = releases.find((entry) => !entry.prerelease) ?? releases[0];
    if (!release) {
      status.textContent = "The first Windows package hasn’t been published yet.";
      return;
    }

    const tag = encodeURIComponent(release.tag_name);
    status.textContent = (release.prerelease ? "Pre-release " : "Release ") + release.tag_name;
    releasePage.href = repository + "/releases/tag/" + tag;
    releasePage.textContent = "Release notes";

    for (const [name, label] of windowsPackages) {
      if (!release.assets.some((asset) => asset.name === name && asset.state === "uploaded")) {
        continue;
      }
      const link = document.createElement("a");
      link.className = downloads.childElementCount === 0
        ? "button button-primary"
        : "button button-outline";
      link.href = repository + "/releases/download/" + tag + "/" + name;
      link.textContent = label;
      const item = document.createElement("li");
      item.append(link);
      downloads.append(item);
    }
    downloads.hidden = false;
  } catch {
    status.textContent = "Automatic download lookup is unavailable. Check GitHub Releases for Windows packages.";
  }
}

showWindowsDownloads();
