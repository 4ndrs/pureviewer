# PureViewer button hierarchy

- Give the main action in each view or dialog a filled accent when it needs emphasis. Use a neutral fill or outline for secondary actions, and quiet icon buttons for routine toolbar controls. Fluent recommends a single primary action and lower-emphasis treatments for groups of minor controls. GNOME uses strong color for the suggested action and flat icon buttons in header bars. [Fluent button layout](https://fluent2.microsoft.design/components/web/react/core/button/usage#layout) · [GNOME buttons](https://developer.gnome.org/hig/patterns/controls/buttons.html#suggested-destructive-actions) · [GNOME header bars](https://developer.gnome.org/hig/patterns/containers/header-bars/)
- Keep the visible “Close tab” label. The red hover in this study is a PureViewer design choice. It warns that closing loses the open tab, while the files stay intact. Apple defines the destructive role by potential data loss, and GNOME presents closing a tab as a standard navigation command. For actions that can discard data, use an explicit label and offer undo or confirmation. [Apple button roles](https://developer.apple.com/design/human-interface-guidelines/buttons#Role) · [GNOME tabs](https://developer.gnome.org/hig/patterns/nav/tabs.html) · [GNOME dialogs](https://developer.gnome.org/hig/patterns/feedback/dialogs.html)
- Give keyboard focus its own visible outline and keep it visible when pointer hover and focus overlap. For the web prototype, check normal-size button labels at 4.5:1 against their backgrounds and meaningful icons and custom focus indicators at 3:1 against adjacent colors. Check each state, including the red close hover. [WCAG contrast minimum](https://www.w3.org/TR/WCAG22/#contrast-minimum) · [WCAG focus visible](https://www.w3.org/TR/WCAG22/#focus-visible) · [W3C non-text contrast guidance](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) · [Fluent interaction states](https://fluent2.microsoft.design/color#interaction-states)

## Applying this to PureViewer

[Carbon’s danger button guidance](https://carbondesignsystem.com/components/button/usage/#danger-button) distinguishes a lower-emphasis destructive option from a final destructive step. Try these roles in both themes with the existing Classic accent.

| Role | Examples | Behavior to compare |
| --- | --- | --- |
| Primary | Save edits, Apply, Choose Folder…, Add to this window | Blue with white text, shade on hover |
| Secondary | Cancel, Back, Rename…, Save all tabs… | Neutral surface or text, no filled blue on hover |
| Destructive option | Close tab, Delete…, Remove shortcut, Clear both locations | Red hover, separate from the primary action |
| Destructive confirmation | Delete saved gallery | Red fill, keyboard focus starts on Cancel |
| Dismissal | Close About, × on a dialog | No destructive styling |
| Selection | Theme, depth, settings categories | Keep selection distinct from hover |

Open `index.html` in a browser. Use Left and Right to compare variants, the top selector to switch dialogs and States to inspect each interaction. This prototype stores nothing. It simulates button appearance only.


## Decision

Use A, Classic. Keep the existing layout. Close tab starts as red text and fills red on hover. Cancel stays gray. The final Delete button stays solid red.
