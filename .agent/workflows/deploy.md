---
description: How to deploy Matrix IPTV to GitHub
---

Follow these steps to upload your code to GitHub and trigger automated builds.

### 1. Initialize Git (If not already done)

```bash
git init
git add .
git commit -m "Initial commit: Matrix IPTV System"
```

### 2. Create a GitHub Repository

Go to [GitHub](https://github.com/new) and create a new repository named `matrix-iptv`.

### 3. Connect Local Repo to GitHub

Replace `[your-username]` with your actual GitHub username:

```bash
git remote add origin https://github.com/[your-username]/matrix-iptv.git
git branch -M main
git push -u origin main
```

### 4. Create a Release

Follow the [maintainer release instructions](../../README.md#maintainer-release-command)
to bump versions and dispatch **Release Build** from the default branch. The
workflow creates the tag and GitHub Release after the Windows, Linux, and macOS
binaries are ready.
