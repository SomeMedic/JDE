#!/usr/bin/env python3
"""Build standalone Code OSS themes from the approved JDE Gallery 02 palette."""

import argparse
import json
from pathlib import Path
import re


HERE = Path(__file__).resolve().parent
GALLERY = HERE.parents[2] / ".omx/design/JDE-Gallery-02"
THEMES = {"D1": "dark", "A1": "dark", "I1": "light", "J1": "light", "E1": "dark"}

# A grouped mapping keeps the modern and classic workbench surfaces in sync.
# Omit high contrast and extension-specific defaults so the registry can resolve them.
UI_ROLES = {
    "bar": """
        titleBar.activeBackground titleBar.inactiveBackground activityBar.background
        sideBar.background modernSideBar.background
        modernUI.shellBackground modernUI.inactiveShellBackground
        modernActivityBar.background modernActivityBar.inactiveBackground
        editorGroupHeader.tabsBackground editorGroupHeader.connectedTabsBackground
        editorGroupHeader.noTabsBackground tab.inactiveBackground tab.unfocusedInactiveBackground
        modernEditorTab.inactiveBackground statusBar.background statusBar.noFolderBackground
        sideBarSectionHeader.background quickInputTitle.background editorHoverWidget.statusBarBackground
        notificationCenterHeader.background keybindingTable.headerBackground
    """,
    "side": """
        menu.background surface.background listFilterWidget.background
        editorMarkerNavigation.background debugExceptionWidget.background
        editorWidget.background editorSuggestWidget.background editorHoverWidget.background
        quickInput.background breadcrumbPicker.background dropdown.listBackground
        peekViewResult.background peekViewTitle.background notifications.background
    """,
    "panel": """
        panel.background terminal.background terminalStickyScroll.background
        panelSectionHeader.background debugToolBar.background
        textBlockQuote.background textCodeBlock.background
    """,
    "paper": """
        editor.background editorGutter.background editorStickyScroll.background
        tab.activeBackground tab.unfocusedActiveBackground modernEditorTab.activeBackground
        modernEditorTab.activeHoverBackground modernEditorTab.activeActionBackground
        modernEditorTab.activeHoverActionBackground breadcrumb.background
        input.background dropdown.background checkbox.background
        peekViewEditor.background peekViewEditorGutter.background
        settings.textInputBackground settings.numberInputBackground
        settings.dropdownBackground settings.checkboxBackground
        minimap.background editorPane.background
    """,
    "tabTop": "tab.hoverBackground tab.unfocusedHoverBackground modernEditorTab.hoverBackground",
    "edge": """
        sideBar.border modernSideBar.border searchEditor.textInputBorder panel.border modernPanel.border
        editorGroup.border panelSection.border terminal.border
        textBlockQuote.border textSeparator.foreground editorWidget.border
        editorHoverWidget.border editorSuggestWidget.border
        input.border dropdown.border checkbox.border settings.textInputBorder
        settings.numberInputBorder settings.dropdownBorder settings.checkboxBorder
        widget.border pickerGroup.border settings.dropdownListBorder
        notebook.cellToolbarSeparator diffEditor.diagonalFill
        keybindingLabel.border keybindingLabel.bottomBorder
        menu.border menu.separatorBackground notifications.border
        notificationCenter.border notificationToast.border
        editorRuler.foreground tree.tableColumnsBorder diffEditor.border
        terminalStickyScroll.border editorStickyScroll.border
    """,
    "transparent": """
        titleBar.border activityBar.border modernActivityBar.border
        surface.border statusBar.border statusBar.noFolderBorder statusBar.debuggingBorder
        tab.border tab.divider tab.activeBorder tab.activeBorderTop tab.hoverBorder
        tab.unfocusedActiveBorder tab.unfocusedActiveBorderTop tab.unfocusedHoverBorder
        editorGroupHeader.tabsBorder editor.lineHighlightBorder editorOverviewRuler.border
        sideBarTitle.border sideBarSectionHeader.border panelSectionHeader.border
        commandCenter.border commandCenter.inactiveBorder
    """,
    "soft": """
        foreground sideBar.foreground icon.foreground commandCenter.foreground
        input.placeholderForeground panelSectionHeader.foreground
        menu.foreground keybindingLabel.foreground notifications.foreground banner.foreground
        debugTokenExpression.name debugTokenExpression.value textPreformat.foreground
        peekViewResult.lineForeground settings.headerForeground
        editorInlayHint.foreground
    """,
    "sub": """
        descriptionForeground titleBar.inactiveForeground activityBar.inactiveForeground
        activityBarTop.inactiveForeground breadcrumb.foreground tab.inactiveForeground
        tab.unfocusedInactiveForeground statusBar.foreground statusBar.noFolderForeground
        panelTitle.inactiveForeground diffEditor.unchangedRegionForeground debugConsole.sourceForeground
        search.resultsInfoForeground list.deemphasizedForeground
        peekViewTitleDescription.foreground editorCodeLens.foreground
        editor.placeholder.foreground
        notificationCenterHeader.foreground editorSuggestWidgetStatus.foreground
        terminal.initialHintForeground terminalCommandDecoration.defaultBackground
    """,
    "dim": """
        disabledForeground editorLineNumber.foreground editorGutter.foldingControlForeground
        gitDecoration.ignoredResourceForeground modernSash.gripForeground
        editor.foldPlaceholderForeground
    """,
    "ink": """
        editor.foreground terminal.foreground editorLineNumber.activeForeground
        titleBar.activeForeground sideBarTitle.foreground sideBarSectionHeader.foreground
        tab.activeForeground tab.unfocusedActiveForeground tab.hoverForeground tab.unfocusedHoverForeground
        modernEditorTab.activeForeground modernEditorTab.hoverForeground modernTab.hoverForeground
        breadcrumb.focusForeground input.foreground dropdown.foreground checkbox.foreground
        editorWidget.foreground quickInput.foreground quickInputList.focusForeground
        editorSuggestWidget.foreground editorSuggestWidget.selectedForeground editorSuggestWidget.selectedIconForeground
        editorHoverWidget.foreground
        list.hoverForeground list.inactiveSelectionForeground
        peekViewTitleLabel.foreground peekViewResult.fileForeground peekViewResult.selectionForeground
        statusBarItem.hoverForeground settings.textInputForeground settings.numberInputForeground
        settings.dropdownForeground settings.checkboxForeground
        editorBracketMatch.foreground
    """,
    "mint": """
        focusBorder textLink.foreground textLink.activeForeground progressBar.background
        activityBar.foreground activityBar.activeBorder activityBar.activeFocusBorder
        activityBarTop.foreground activityBarTop.activeBorder
        modernActivityBarItem.activeForeground modernActivityBarItem.hoverForeground
        panelTitle.activeForeground panelTitle.activeBorder modernTab.activeForeground
        breadcrumb.activeSelectionForeground tab.activeModifiedBorder tab.inactiveModifiedBorder
        tab.unfocusedActiveModifiedBorder tab.unfocusedInactiveModifiedBorder
        editorGroup.dropIntoPromptBorder editorLink.activeForeground editorBracketMatch.border
        editorHoverWidget.highlightForeground editorSuggestWidget.highlightForeground
        editorSuggestWidget.focusHighlightForeground pickerGroup.foreground
        quickInputList.focusHighlightForeground quickInputList.focusIconForeground
        list.activeSelectionIconForeground list.highlightForeground
        list.focusHighlightForeground list.focusOutline
        list.dropBetweenBackground menu.selectionForeground
        inputOption.activeBorder inputOption.activeForeground commandCenter.activeForeground
        button.background badge.background activityBarBadge.background
        statusBar.focusBorder statusBarItem.focusBorder statusBarItem.prominentForeground
        statusBarItem.remoteForeground statusBar.debuggingForeground
        activityBar.dropBorder panel.dropBorder sash.hoverBorder
        button.secondaryForeground settings.modifiedItemIndicator
        settings.focusedRowBorder
        settings.settingsHeaderHoverForeground
        editorOverviewRuler.bracketMatchForeground
        terminalCommandGuide.foreground banner.iconForeground profileBadge.background
        checkbox.selectBorder tab.dragAndDropBorder peekView.border
        extensionButton.background extensionButton.prominentBackground
    """,
    "badge": """
        badge.foreground activityBarBadge.foreground button.foreground profileBadge.foreground
        extensionButton.foreground extensionButton.prominentForeground
    """,
    "active": """
        list.activeSelectionBackground list.focusBackground quickInputList.focusBackground
        actionBar.toggledBackground checkbox.selectBackground debugView.stateLabelBackground
        editorSuggestWidget.selectedBackground inputOption.activeBackground
        menu.selectionBackground button.secondaryBackground toolbar.activeBackground
        modernTab.activeBackground tab.selectedBackground peekViewResult.selectionBackground
        statusBarItem.remoteBackground statusBar.debuggingBackground
        statusBarItem.prominentBackground settings.focusedRowBackground
    """,
    "halo": """
        activityBar.activeBackground modernActivityBarItem.activeBackground
        modernActivityBarItem.hoverBackground modernTab.hoverBackground
        list.inactiveSelectionBackground list.hoverBackground
        toolbar.hoverBackground inputOption.hoverBackground keybindingLabel.background
        statusBarItem.hoverBackground statusBarItem.compactHoverBackground
        editorInlayHint.background editorBracketMatch.background
        commandCenter.activeBackground button.secondaryHoverBackground
        editorStickyScrollHover.background terminalStickyScrollHover.background
        settings.rowHoverBackground banner.background textPreformat.background
        list.inactiveFocusBackground diffEditor.unchangedRegionBackground
    """,
    "rowFill": "editor.lineHighlightBackground editor.inactiveLineHighlightBackground",
    "selection": "selection.background editor.selectionBackground terminal.selectionBackground",
    "selectedText": "editor.selectionForeground terminal.selectionForeground",
    "caret": "editorCursor.foreground terminalCursor.foreground terminalOverviewRuler.cursorForeground",
    "guide": "editorIndentGuide.background1 tree.inactiveIndentGuidesStroke editorWhitespace.foreground",
    "activeGuide": "editorIndentGuide.activeBackground1 tree.indentGuidesStroke",
    "accent": """
        editorGutter.modifiedBackground editorOverviewRuler.modifiedForeground
        minimapGutter.modifiedBackground editorOverviewRuler.infoForeground
        editorInfo.foreground problemsInfoIcon.foreground inputValidation.infoBorder
        debugIcon.startForeground charts.blue
    """,
    "activeMod": """
        gitDecoration.modifiedResourceForeground gitDecoration.renamedResourceForeground
        gitDecoration.stageModifiedResourceForeground
    """,
    "added": """
        gitDecoration.addedResourceForeground gitDecoration.untrackedResourceForeground
        editorGutter.addedBackground editorOverviewRuler.addedForeground minimapGutter.addedBackground
        terminalCommandDecoration.successBackground testing.iconPassed charts.green
    """,
    "danger": """
        errorForeground editorError.foreground editorOverviewRuler.errorForeground
        editorBracketHighlight.unexpectedBracket.foreground editorGutter.deletedBackground
        minimapGutter.deletedBackground minimap.errorHighlight
        gitDecoration.deletedResourceForeground gitDecoration.conflictingResourceForeground
        gitDecoration.stageDeletedResourceForeground list.errorForeground
        inputValidation.errorForeground inputValidation.errorBorder
        statusBarItem.errorForeground terminalCommandDecoration.errorBackground
        notificationsErrorIcon.foreground problemsErrorIcon.foreground
        testing.iconFailed testing.iconErrored debugIcon.stopForeground charts.red
        debugExceptionWidget.border debugConsole.errorForeground debugTokenExpression.error
        debugIcon.breakpointForeground
    """,
    "warning": """
        editorWarning.foreground editorOverviewRuler.warningForeground minimap.warningHighlight
        list.warningForeground statusBarItem.warningForeground notificationsWarningIcon.foreground
        inputValidation.warningForeground inputValidation.warningBorder
        problemsWarningIcon.foreground editorOverviewRuler.findMatchForeground
        minimap.findMatchHighlight debugConsole.warningForeground charts.yellow charts.orange
        debugIcon.breakpointCurrentStackframeForeground
    """,
    "errFill": "inputValidation.errorBackground statusBarItem.errorBackground",
    "warnFill": "inputValidation.warningBackground statusBarItem.warningBackground",
    "fn": "symbolIcon.functionForeground symbolIcon.methodForeground symbolIcon.constructorForeground",
    "type": "symbolIcon.classForeground symbolIcon.interfaceForeground symbolIcon.enumeratorForeground",
    "kw": "symbolIcon.keywordForeground symbolIcon.namespaceForeground charts.purple debugTokenExpression.boolean",
    "num": "symbolIcon.numberForeground symbolIcon.enumeratorMemberForeground debugTokenExpression.number",
    "str": "symbolIcon.stringForeground debugTokenExpression.string",
    "findText": "editor.findMatchForeground",
    "find": "editor.findMatchBackground",
    "mark": "editor.findMatchHighlightForeground",
    "markFill": """
        editor.findMatchHighlightBackground searchEditor.findMatchBackground
        terminal.findMatchHighlightBackground peekViewEditor.matchHighlightBackground
        peekViewResult.matchHighlightBackground list.filterMatchBackground
    """,
    "insertFill": "diffEditor.insertedTextBackground",
    "removeFill": "diffEditor.removedTextBackground",
}

# The same six accents apply before and after the language server starts.
# A specific scope such as keyword.operator overrides the broader keyword rule.
TOKEN_ROLES = {
    "ink": (
        "variable parameter property label operator",
        "variable entity.name.variable keyword.operator punctuation meta.embedded "
        "variable.parameter support.variable variable.other.property",
    ),
    "comment": ("comment", "comment punctuation.definition.comment"),
    "kw": (
        "keyword decorator",
        "keyword storage.modifier storage.type constant.language variable.language "
        "entity.name.decorator punctuation.definition.annotation keyword.operator.word "
        "keyword.operator.logical.python keyword.operator.new keyword.operator.expression",
    ),
    "fn": (
        "function method macro event",
        "entity.name.function support.function variable.function "
        "entity.name.tag entity.other.attribute-name support.type.property-name",
    ),
    "type": (
        "namespace type struct class interface enum typeParameter",
        "entity.name.type entity.name.class entity.name.namespace entity.name.module "
        "entity.name.struct entity.name.enum entity.other.inherited-class support.type support.class "
        "storage.type.primitive storage.type.numeric storage.type.built-in entity.name.section",
    ),
    "str": ("string regexp", "string constant.regexp string.regexp markup.inline.raw"),
    "num": (
        "number enumMember variable.readonly property.readonly",
        "constant.numeric constant.character constant.other support.constant "
        "variable.other.constant variable.other.enummember entity.name.constant",
    ),
}


def rgb(color):
    return tuple(int(color[i:i + 2], 16) for i in (1, 3, 5))


def mix(base, overlay, alpha):
    channels = zip(rgb(base), rgb(overlay))
    return "#" + "".join(f"{round(a + (b - a) * alpha):02X}" for a, b in channels)


def workbench_colors(theme):
    c = theme["colors"]
    dark = theme["appearance"] == "dark"
    # Workspace-02/source/search.css defines stronger accents for light search results.
    # The workbench shares its active foreground across search and explorer rows.
    active_text = c["mint"] if dark else mix("#000000", c["mint"], .80)
    roles = dict(c,
                 transparent="#00000000", activeGuide=c["dim"] + "85",
                 findText="#382718", find="#FFCF80",
                 mark=c["warning"] if dark else mix("#000000", c["warning"], .79),
                 markFill=c["warning"] + "29",
                 insertFill=c["added"] + "21", removeFill=c["danger"] + "24")
    colors = {}
    for role, keys in UI_ROLES.items():
        for key in keys.split():
            if key in colors:
                raise ValueError(f"duplicate mapping for {key}")
            colors[key] = roles[role]
    # Use the approved accent on dark panels. Its light variant needs a little
    # more contrast on the tinted backgrounds of messages and diagnostics.
    info_text = c["accent"] if dark else mix("#000000", c["accent"], .89)
    button_hover = mix(c["mint"], c["badge"], .08)
    extra = {
        "commandCenter.background": "#FFFFFF0B",
        "button.hoverBackground": button_hover,
        "extensionButton.hoverBackground": button_hover,
        "extensionButton.prominentHoverBackground": button_hover,
        "button.separator": c["badge"] + "66",
        "extensionButton.separator": c["badge"] + "66",
        "widget.shadow": "#070C1A40" if dark else "#102C4E20",
        "listFilterWidget.shadow": "#070C1A30" if dark else "#102C4E16",
        "scrollbar.shadow": "#070C1A25" if dark else "#102C4E12",
        "inputValidation.infoBackground": mix(c["side"], c["accent"], .075),
        "inputValidation.infoForeground": info_text,
        "notificationsInfoIcon.foreground": info_text,
        "debugConsole.infoForeground": info_text,
        "debugConsoleInputIcon.foreground": info_text,
        "debugView.stateLabelForeground": active_text,
        "editor.hoverHighlightBackground": c["accent"] + "18",
        "editor.symbolHighlightBackground": c["accent"] + "22",
        "editor.linkedEditingBackground": c["mint"] + "1F",
        "editor.foldBackground": c["sub"] + "13",
        "editor.stackFrameHighlightBackground": c["warning"] + "22",
        "editor.focusedStackFrameHighlightBackground": c["mint"] + "1F",
        "list.dropBackground": c["mint"] + "29",
        "list.focusForeground": active_text,
        "list.activeSelectionForeground": active_text,
        "panelTitleBadge.background": c["mint"],
        "panelTitleBadge.foreground": c["badge"],
        "editor.inactiveSelectionBackground": c["selection"] + "80",
        "terminal.inactiveSelectionBackground": c["selection"] + "80",
        "terminal.findMatchBackground": c["warning"] + "40",
        "editor.selectionHighlightBackground": c["accent"] + "26",
        "editor.wordHighlightBackground": c["accent"] + "24",
        "editor.wordHighlightStrongBackground": c["accent"] + "38",
        "minimap.selectionHighlight": c["accent"] + "70",
        "diffEditor.insertedLineBackground": c["added"] + "12",
        "diffEditor.removedLineBackground": c["danger"] + "13",
        "editorGroup.dropBackground": c["mint"] + "1A",
        "scrollbarSlider.background": c["sub"] + "47",
        "scrollbarSlider.hoverBackground": c["sub"] + "6B",
        "scrollbarSlider.activeBackground": c["sub"] + "89",
    }
    for i, key in enumerate(("type", "kw", "fn", "str", "num", "accent"), start=1):
        extra[f"editorBracketHighlight.foreground{i}"] = c[key]

    # Preserve the shell's ANSI color identities even with E1's red and gold syntax.
    ansi = dict(Red="danger", Green="added", Yellow="warning", Blue="tFn",
                Magenta="tKw", Cyan="mint")
    if theme["id"] == "E1":
        ansi.update(Red="tKw", Yellow="tFn", Blue="type", Magenta="num")
    for name, key in ansi.items():
        extra["terminal.ansi" + name] = c[key]
        extra["terminal.ansiBright" + name] = mix(c[key], "#FFFFFF" if dark else "#000000", .15)
    extra.update({
        "terminal.ansiBlack": "#101416",
        "terminal.ansiBrightBlack": c["dim"],
        "terminal.ansiWhite": "#E7EAF0",
        "terminal.ansiBrightWhite": "#FFFFFF",
    })
    if colors.keys() & extra.keys():
        raise ValueError(f"duplicate color mapping {colors.keys() & extra.keys()}")
    colors.update(extra)
    return dict(sorted(colors.items()))


def build(theme):
    c = theme["colors"]
    semantic, tokens = {}, []
    for role, (selectors, scopes) in TOKEN_ROLES.items():
        # One shared token color must remain legible on both editor and current line.
        color = c["row-" + role]
        semantic.update({selector: color for selector in selectors.split()})
        style = {"foreground": color}
        if role in ("kw", "comment"):
            style["fontStyle"] = "italic"
        tokens.append({"scope": scopes.split(), "settings": style})
    for scope, role in (("invalid", "danger"), ("markup.inserted", "added"),
                        ("markup.deleted", "danger"), ("markup.changed", "modified"),
                        ("markup.heading", "fn"), ("markup.underline.link", "mint")):
        tokens.append({"scope": [scope], "settings": {"foreground": c[role]}})
    for style in ("bold", "italic", "underline"):
        tokens.append({"scope": ["markup." + style], "settings": {"fontStyle": style}})
    return {
        "$schema": "vscode://schemas/color-theme",
        "name": "JDE · " + theme["name"],
        "type": theme["appearance"],
        "colors": workbench_colors(theme),
        "tokenColors": tokens,
        "semanticHighlighting": True,
        "semanticTokenColors": semantic,
    }


def luminance(color):
    def linear(channel):
        v = channel / 255
        return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4

    red, green, blue = map(linear, rgb(color))
    return .2126 * red + .7152 * green + .0722 * blue


def contrast(a, b):
    a, b = sorted((luminance(a), luminance(b)))
    return (b + .05) / (a + .05)


def composite(base, overlay):
    return mix(base, overlay, int(overlay[7:], 16) / 255)


def check_contrast(colors, semantic):
    ratios = {}
    for surface in ("sideBar", "editor", "input", "button", "activityBarBadge", "terminal", "statusBar",
                    "menu", "quickInput", "editorWidget", "editorHoverWidget", "editorSuggestWidget",
                    "dropdown", "notifications", "notificationCenterHeader", "banner", "extensionButton"):
        ratios[surface] = contrast(colors[surface + ".foreground"], colors[surface + ".background"])
    for state in ("editor.selection", "terminal.selection", "editor.findMatch", "tab.active",
                  "tab.inactive", "tab.hover", "list.activeSelection", "quickInputList.focus",
                  "statusBarItem.warning", "statusBarItem.error", "statusBarItem.prominent",
                  "menu.selection", "editorSuggestWidget.selected", "inputValidation.info",
                  "inputValidation.error", "inputValidation.warning", "button.secondary",
                  "extensionButton.prominent", "debugView.stateLabel"):
        ratios[state] = contrast(colors[state + "Foreground"], colors[state + "Background"])
    for fg, bg in (
        ("editorLineNumber.foreground", "editor.background"),
        ("editorLineNumber.activeForeground", "editor.lineHighlightBackground"),
        ("panelTitle.activeForeground", "panel.background"),
        ("button.foreground", "button.hoverBackground"),
        ("button.secondaryForeground", "button.secondaryHoverBackground"),
        ("extensionButton.foreground", "extensionButton.hoverBackground"),
        ("extensionButton.prominentForeground", "extensionButton.prominentHoverBackground"),
        ("notificationsInfoIcon.foreground", "notifications.background"),
        ("notificationsWarningIcon.foreground", "notifications.background"),
        ("notificationsErrorIcon.foreground", "notifications.background"),
        ("quickInputList.focusHighlightForeground", "quickInputList.focusBackground"),
        ("debugConsole.errorForeground", "panel.background"),
        ("debugConsole.infoForeground", "panel.background"),
        ("descriptionForeground", "editorWidget.background"),
        ("errorForeground", "debugExceptionWidget.background"),
        ("input.placeholderForeground", "input.background"),
        ("gitDecoration.modifiedResourceForeground", "list.activeSelectionBackground"),
        ("gitDecoration.addedResourceForeground", "list.activeSelectionBackground"),
    ):
        ratios[f"{fg}/{bg}"] = contrast(colors[fg], colors[bg])
    for key, value in semantic.items():
        for bg in ("editor.background", "editor.lineHighlightBackground"):
            ratios[f"{key}/{bg}"] = contrast(value, colors[bg])
    for key in ("inserted", "removed"):
        overlay = colors[f"diffEditor.{key}TextBackground"]
        for area, fg, bg in (("active", "list.activeSelectionForeground", "list.activeSelectionBackground"),
                             ("normal", "sideBar.foreground", "sideBar.background")):
            ratios[f"{area} {key}"] = contrast(colors[fg], composite(colors[bg], overlay))
    ratios["editor find"] = contrast(colors["editor.findMatchHighlightForeground"],
                                     composite(colors["editor.background"],
                                               colors["editor.findMatchHighlightBackground"]))
    ratios["commands"] = contrast(colors["commandCenter.foreground"],
                                  composite(colors["titleBar.activeBackground"],
                                            colors["commandCenter.background"]))
    return ratios



def check(code, theme):
    colors = theme["colors"]
    semantic = theme["semanticTokenColors"]
    shell = ("titleBar.activeBackground", "titleBar.inactiveBackground", "activityBar.background",
             "sideBar.background", "modernSideBar.background")
    if len({colors[role] for role in shell}) != 1:
        raise ValueError(f"{code}: discontinuous title and sidebar backgrounds")
    if theme["type"] != THEMES[code] or not theme["semanticHighlighting"] or "include" in theme:
        raise ValueError(f"{code}: invalid theme appearance or external dependency")
    values = list(colors.values()) + list(semantic.values())
    for rule in theme["tokenColors"]:
        if not rule["scope"] or not rule["settings"]:
            raise ValueError(f"{code}: empty TextMate rule")
        if "foreground" in rule["settings"]:
            values.append(rule["settings"]["foreground"])
    if not all(re.fullmatch(r"#[a-fA-F0-9]{6}(?:[a-fA-F0-9]{2})?", v) for v in values):
        raise ValueError(f"{code}: invalid color")
    for role, (selectors, scopes) in TOKEN_ROLES.items():
        rule = next(r for r in theme["tokenColors"] if r["scope"] == scopes.split())
        if any(semantic[k] != rule["settings"]["foreground"] for k in selectors.split()):
            raise ValueError(f"{code}: semantic and TextMate colors differ for {role}")
    ratios = check_contrast(colors, semantic)
    worst = min(ratios, key=ratios.get)
    if ratios[worst] < 4.5:
        raise ValueError(f"{code}: {worst} contrast is {ratios[worst]:.2f}")
    print(f"{code}: {len(colors)} UI colors, {len(theme['tokenColors'])} TextMate rules, "
          f"{len(semantic)} semantic selectors, {len(ratios)} contrasts, "
          f"minimum {ratios[worst]:.2f}:1 ({worst})")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Validate the shipped files without writing")
    parser.add_argument("--gallery", type=Path, default=GALLERY, help="Path to JDE-Gallery-02")
    args = parser.parse_args()
    source = args.gallery / "media/Themes-01/themes.json"
    reference = args.gallery / "kits/Workspace-02/source/themes.json"
    if source.is_file():
        data = json.loads(source.read_text(encoding="utf-8"))
        if data != json.loads(reference.read_text(encoding="utf-8")):
            raise ValueError("Gallery and Workspace-02 palettes differ")
        themes = {item["id"]: build(item) for item in data}
        if themes.keys() != THEMES.keys() or len(data) != len(THEMES):
            raise ValueError("Unexpected Gallery theme IDs")
    elif args.check and args.gallery == GALLERY:
        print("Gallery unavailable. Validating standalone themes only.")
        themes = {}
    else:
        parser.error(f"Approved palette missing at {source}")
    files = {}
    keys = None
    for code in THEMES:
        path = HERE / (code + ".json")
        if args.check:
            theme = json.loads(path.read_text(encoding="utf-8"))
            if themes and themes[code] != theme:
                raise ValueError(f"{path.name} differs from the approved Gallery")
        else:
            theme = themes[code]
        check(code, theme)
        if keys is not None and keys != theme["colors"].keys():
            raise ValueError(f"{code}: mismatched UI keys")
        keys = theme["colors"].keys()
        files[path] = json.dumps(theme, ensure_ascii=False, indent=2) + "\n"
    if not args.check:
        for path, contents in files.items():
            path.write_text(contents, encoding="utf-8")


if __name__ == "__main__":
    main()
