/** Roadmap data. Keep statuses honest: 'shipped' only after users have it. */

export type RoadmapStatus = 'now' | 'next' | 'later' | 'shipped';

export interface RoadmapItem {
  title: string;
  description: string;
  status: RoadmapStatus;
  /** GitHub issue URL, when one exists. */
  issue?: string;
  /** Target release, when known. */
  target?: string;
}

const ISSUES = 'https://github.com/hsr88/mouzi/issues';

export const roadmap: RoadmapItem[] = [
  // Now
  {
    title: 'Folder picker for rule destinations',
    description:
      'A picker next to the destination field. Relative destinations are preserved when the folder is inside the watched folder; absolute paths work outside it.',
    status: 'shipped',
    issue: `${ISSUES}/52`,
    target: 'v0.1.6',
  },
  {
    title: 'Tooltips and accessibility labels',
    description: 'Translated tooltips and accessible names for all icon-only buttons.',
    status: 'shipped',
    issue: `${ISSUES}/52`,
    target: 'v0.1.6',
  },
  {
    title: 'Quick enable/disable on rule rows',
    description: 'Toggle any rule without opening the editor.',
    status: 'shipped',
    target: 'v0.1.6',
  },

  // Next
  {
    title: 'History search and filters',
    description: 'Filter by filename, rule, extension and date; review selected runs before undo.',
    status: 'shipped',
    target: 'v0.2.0',
    issue: `${ISSUES}/52`,
  },
  {
    title: 'AppImage icon fix',
    description:
      'Replace the broken absolute icon link and test AppImage installation with AppManager.',
    status: 'shipped',
    issue: `${ISSUES}/53`,
    target: 'v0.1.6',
  },
  {
    title: 'Signed Windows releases',
    description: 'Production code signing through SignPath Foundation. Certificate issuance is in progress.',
    status: 'next',
  },

  // Later
  {
    title: 'Recursive folder watching',
    description: 'Optional deep watching with protection against processing destination folders and move loops.',
    status: 'later',
    issue: `${ISSUES}/52`,
  },
  {
    title: 'Size and date rule conditions',
    description: 'Combine file-size and UTC modification-date limits with extension and filename conditions.',
    status: 'shipped',
    target: 'v0.2.0',
    issue: `${ISSUES}/52`,
  },
  {
    title: 'Extensionless file detection',
    description: 'Detect recognized extensionless files by magic bytes and route them through existing rules.',
    status: 'shipped',
    issue: `${ISSUES}/49`,
    target: 'v0.1.6',
  },
  {
    title: 'Automatic screenshot cleanup',
    description:
      'Optionally move screenshots older than a chosen number of days from system and custom screenshot folders to the Recycle Bin.',
    status: 'later',
  },

  // Shipped
  {
    title: 'Linux packages',
    description: 'AppImage, DEB and RPM builds for x86_64.',
    status: 'shipped',
    target: 'v0.1.5',
  },
  {
    title: 'Scheduled organization',
    description: 'Automatic organization at up to four fixed times per day.',
    status: 'shipped',
    target: 'v0.1.5',
  },
  {
    title: 'Safer organization, selective batches and automatic updates',
    description:
      'Adds signed in-app updater packages, selected-file batches, Recycle Bin actions, extension normalization, custom notifications, history confirmation and clearer Organize wording.',
    status: 'shipped',
    target: 'v0.1.6',
  },
  {
    title: 'Preview, Suggest mode and rename templates',
    description: 'Approve selected operations, process only new files, rename in place and review misleading executable filenames. Optional Windows Explorer folder integration.',
    status: 'shipped',
    target: 'v0.2.0',
  },
  {
    title: 'Rule testing, duplication, file age and name cleanup',
    description: 'Test one file, copy rules, filter by time since modification and sort into dated folders by quarter.',
    status: 'shipped',
    target: 'v0.3.0',
    issue: 'https://github.com/hsr88/mouzi/issues/73',
  },
  {
    title: 'Lower memory use in the Windows tray',
    description: 'Mouzi releases WebView2 after you close the tray panel and Settings. Folder monitoring and scheduled runs continue.',
    status: 'shipped',
    target: 'v0.3.1',
    issue: 'https://github.com/hsr88/mouzi/issues/60',
  },
];
