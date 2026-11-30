//! Setup guide copy with numbered placeholders for highlighted labels and literals.

pub(super) type GuideBullet = (&'static str, &'static [&'static str]);
pub(super) type StepItem = (&'static str, &'static [GuideBullet]);

pub(super) const OAUTH_STEPS: &[StepItem] = &[
    (
        "Choose Personal or External OAuth",
        &[
            ("Open {0} and sign in.", &["console.cloud.google.com"]),
            (
                "For one Google account, find {0} in Google Cloud Help and create a Desktop app client.",
                &["Quick setup for personal use (Personal mode)"],
            ),
            (
                "Enable Drive API in Step 2, then go to Step 6. Personal mode skips the unverified-app warning and seven-day testing expiry.",
                &[],
            ),
            (
                "Personal mode still requires a {0}. Sign in as the Google account that created the app.",
                &["Client ID and Client Secret"],
            ),
            (
                "For multiple accounts or an existing External project, use {0} and follow all steps. To create a project, click the {1} (top-left) → {2} → name it (e.g. {3}) → {4}.",
                &["External", "project picker", "New Project", "OpenDrive", "Create"],
            ),
        ],
    ),
    (
        "Enable the Google Drive API",
        &[
            ("Open {0}.", &["APIs & Services → Library"]),
            ("Search for {0}, open it, and click {1}.", &["Google Drive API", "Enable"]),
        ],
    ),
    (
        "External: Configure Google Auth platform",
        &[
            (
                "Open {0} (or {1}) and click {2}.",
                &["Google Auth platform", "OAuth consent screen", "Get Started"],
            ),
            (
                "Set App name ({0}), Support email, the {1} audience, and Developer email.",
                &["OpenDrive", "External"],
            ),
        ],
    ),
    (
        "External: Audience & Drive Scope",
        &[
            (
                "Under {0}, add your Gmail to {1} (tokens expire after 7 days) or click {2}.",
                &["Audience", "Test users", "Publish app → Confirm"],
            ),
            (
                "Under {0}, add {1} (or {2}) and select {3}.",
                &[
                    "Data Access → Add or remove scopes",
                    "https://www.googleapis.com/auth/drive",
                    ".../drive.readonly",
                    "Save",
                ],
            ),
        ],
    ),
    (
        "External: Create a Desktop App OAuth Client",
        &[
            (
                "Open {0} (or {1}).",
                &[
                    "Clients → + Create Client",
                    "Credentials → + Create Credentials → OAuth client ID",
                ],
            ),
            (
                "Choose Application type {0}, then click {1}. The loopback address {2} works automatically.",
                &["Desktop app", "Create", "http://127.0.0.1"],
            ),
        ],
    ),
    (
        "Paste credentials & connect in OpenDrive",
        &[
            (
                "Copy {0} ({1}) and {2} ({3}).",
                &["Client ID", "...apps.googleusercontent.com", "Client Secret", "GOCSPX-..."],
            ),
            (
                "Click {0} or {1}. If an unverified-app warning appears, click {2}.",
                &["Sign in with Google", "Copy Link", "Advanced → Continue"],
            ),
        ],
    ),
];

pub(super) const SERVICE_ACCOUNT_STEPS: &[StepItem] = &[
    (
        "Enable Google Drive API",
        &[(
            "Enable {0} in your project as shown in Option A, Step 2. No OAuth client is needed.",
            &["Google Drive API"],
        )],
    ),
    (
        "Create a Service Account & JSON Key",
        &[
            (
                "Go to {0}, then click {1}.",
                &[
                    "IAM & Admin → Service Accounts → + Create Service Account",
                    "Done",
                ],
            ),
            ("Open the service account and select {0} to download the {1} file.", &["Keys → Add key → Create new key → JSON → Create", ".json"]),
        ],
    ),
    (
        "Share Drive folders with client_email",
        &[
            ("Copy {0} ({1}) from the JSON.", &["client_email", "...@<project>.iam.gserviceaccount.com"]),
            (
                "With Editor access to a shared {0} folder, a service account can modify existing files but cannot upload new files.",
                &["My Drive"],
            ),
            (
                "To upload new files, grant permission to add files in a {0} or sign in through the browser to upload to My Drive as a Google user.",
                &["Shared Drive"],
            ),
        ],
    ),
    (
        "Connect in OpenDrive",
        &[(
            "Select {0}, drop or paste the JSON, and click {1}.",
            &["Service Account JSON (No Login)", "Connect Service Account"],
        )],
    ),
];

pub(super) const TROUBLESHOOTING_TIPS: &[StepItem] = &[
    (
        "Missing scope / insufficient permissions (403)",
        &[(
            "Open {0}, check {1} (or {2}), select {3}, then sign in again.",
            &[
                "Google Auth platform → Data Access → Add or remove scopes",
                "https://www.googleapis.com/auth/drive",
                ".../drive.readonly",
                "Save",
            ],
        )],
    ),
    (
        "403 access_denied (app in Testing)",
        &[("Add your Gmail under {0}, or click {1}.", &["Audience → Test users", "Publish app"])],
    ),
    (
        "redirect_uri_mismatch",
        &[("Set the OAuth client's Application type to {0} instead of {1}.", &["Desktop app", "Web application"])],
    ),
    (
        "Multiple Google accounts",
        &[(
            "Use {0} for multiple accounts. Personal mode only works for the account that created the app.",
            &["External"],
        )],
    ),
];
