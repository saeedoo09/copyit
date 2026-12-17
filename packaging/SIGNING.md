# Keys and signing / المفاتيح والتوقيع

Nothing secret is ever written in this repository. The keys live on your own
computer and in the repository's GitHub settings only.

لا يُكتب أي شيء سري في هذا المستودع. تبقى المفاتيح على جهازك وفي إعدادات
المستودع على GitHub فقط.

## 1. Update key / مفتاح التحديثات

copyIT only installs updates signed with this key. Make it once, on your own
computer (Node.js needed):

لا يثبّت copyIT إلا التحديثات الموقّعة بهذا المفتاح. أنشئه مرة واحدة على جهازك
(يحتاج إلى Node.js):

```
npx @tauri-apps/cli signer generate -w "%USERPROFILE%\copyit-updater.key"
```

It asks for a password, then writes two files: `copyit-updater.key` (private)
and `copyit-updater.key.pub` (public).

سيطلب كلمة مرور، ثم يكتب ملفين: `copyit-updater.key` (خاص)
و`copyit-updater.key.pub` (عام).

Then, on GitHub: **Settings → Secrets and variables → Actions**:

ثم في GitHub: **Settings → Secrets and variables → Actions**:

| Where / أين | Name / الاسم | Value / القيمة |
|---|---|---|
| Variables | `UPDATER_PUBKEY` | the content of `copyit-updater.key.pub` / محتوى الملف العام |
| Secrets | `TAURI_SIGNING_PRIVATE_KEY` | the content of `copyit-updater.key` / محتوى الملف الخاص |
| Secrets | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the password / كلمة المرور |

**Keep a backup of the private key and its password.** If they are lost,
copies of copyIT that are already installed can never update themselves again.

**احتفظ بنسخة احتياطية من المفتاح الخاص وكلمة مروره.** إذا فُقدا، فلن تستطيع
نسخ copyIT المثبتة بالفعل تحديث نفسها أبدًا.

## 2. Code signing with SignPath / توقيع البرنامج عبر SignPath

Unsigned programs make Windows SmartScreen warn people, and the Windows 11
right-click menu extension needs a signed package. SignPath Foundation signs
open-source projects for free: apply at https://signpath.org/apply.

البرامج غير الموقّعة تجعل SmartScreen يحذّر المستخدمين، وامتداد قائمة الزر
الأيمن في Windows 11 يحتاج إلى حزمة موقّعة. تقدّم SignPath Foundation التوقيع
مجانًا للمشروعات مفتوحة المصدر: قدّم طلبك من https://signpath.org/apply.

Once accepted, in SignPath / بعد القبول، في SignPath:

1. A project with the slug `copyit`, linked to this GitHub repository.
2. Three artifact configurations / ثلاثة إعدادات للملفات:
   - `exe`: a zip that contains `copyit.exe` and, when present,
     `copyit_shell.dll` (Authenticode).
   - `installer`: a zip that contains `copyIT_*_x64-setup.exe` (Authenticode).
   - `msix`: a zip that contains `copyit-shell.msix` (MSIX / AppX).
3. A signing policy, by default `release-signing` (another name: set the
   variable `SIGNPATH_POLICY`).

On GitHub / في GitHub:

| Where / أين | Name / الاسم |
|---|---|
| Variables | `SIGNPATH_ORGANIZATION_ID` |
| Secrets | `SIGNPATH_API_TOKEN` |
| Variables | `MSIX_PUBLISHER`: the signing certificate's subject exactly, e.g. `CN=…, O=…, C=…` / اسم صاحب الشهادة كما هو |

`MSIX_PUBLISHER` turns on copyIT's entries in the new Windows 11 menu: they
come in a small package that Windows installs only when it is signed and its
publisher matches the certificate. Without it, the entries are in
"Show more options".

يفعّل `MSIX_PUBLISHER` إدخالات copyIT في قائمة Windows 11 الجديدة: فهي تأتي في
حزمة صغيرة لا يثبّتها Windows إلا إذا كانت موقّعة ويطابق ناشرها الشهادة. وبدونه
تظهر الإدخالات تحت «عرض المزيد من الخيارات».

The release workflow signs as soon as these exist; until then it builds
unsigned files.

يوقّع سير عمل الإصدار تلقائيًا بمجرد وجود هذه القيم؛ وقبل ذلك يبني ملفات غير
موقّعة.

## 3. Making a release / إصدار نسخة جديدة

1. Set the version in `app/src-tauri/tauri.conf.json` and `Cargo.toml`.
   / غيّر رقم الإصدار في الملفين.
2. Push a tag / ارفع وسمًا: `git tag v0.1.0 && git push origin v0.1.0`
3. GitHub Actions makes a **draft** release with the installer, the portable
   zip and `latest.json`. Check it, then press **Publish**.
   / يُنشئ GitHub Actions إصدارًا **مسودة**. راجعه ثم اضغط **Publish**.
4. winget (first time by hand): download the `winget-…` artifact of the run
   and submit its folder to https://github.com/microsoft/winget-pkgs.
   / winget: نزّل ملفات `winget-…` من صفحة التشغيل وقدّمها إلى winget-pkgs.
