using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;
namespace DeepSeekFloat {
    internal sealed class SettingsDialog : Form {
        private enum Page { Window, Shortcuts, Selection, Commands, Modes }
        private static readonly int[] PageHeights={300,196,106,436,516};
        private const int DefaultWidth=460,DefaultHeight=560,BodyTop=100,FooterHeight=68;
        private const string SavedMessage="已保存";
        private readonly HotkeyBox toggle,capture,screenshot;
        private readonly PanelSwitch focus=new PanelSwitch("唤出后直接在输入框打字");
        private readonly PanelSwitch dock=new PanelSwitch("拖到屏幕边缘时收纳为标签");
        private readonly PanelSwitch automaticSelection=new PanelSwitch("启用全局划词浮窗");
        private readonly PanelSwitch clipboardFallback=new PanelSwitch("UIA 取不到文字时尝试复制");
        private readonly PanelChoices hideMode=new PanelChoices("任务栏","托盘");
        private readonly PanelChoices windowMode=new PanelChoices("自定义尺寸","小窗模式","阅读模式");
        private readonly PanelChoices themeChoice=new PanelChoices("跟随系统","浅色","深色");
        private readonly PanelChoices opacityChoice=new PanelChoices("100%","85%","70%");
        private readonly Label error=new Label {AutoSize=false,BackColor=Color.Transparent,ForeColor=PanelTheme.Error};
        private readonly Label hint=new Label {AutoSize=false,BackColor=Color.Transparent,ForeColor=PanelTheme.Muted};
        private readonly Panel surface=new Panel {Name="settings-surface",Dock=DockStyle.Fill,BackColor=PanelTheme.Back};
        private readonly Panel body=new Panel {Name="settings-body",AutoScroll=true,BackColor=PanelTheme.Back,TabStop=false};
        private readonly PanelChoices pageTabs=new PanelChoices("窗口","快捷键","划词","快捷指令","聊天模式") {Name="settings-tabs",AccessibleName="设置页签",AccessibleRole=AccessibleRole.PageTabList};
        private readonly Panel windowPage=new Panel {Name="settings-window",BackColor=PanelTheme.Back,TabStop=false};
        private readonly Panel shortcutsPage=new Panel {Name="settings-shortcuts",BackColor=PanelTheme.Back,TabStop=false};
        private readonly Panel selectionPage=new Panel {Name="settings-selection",BackColor=PanelTheme.Back,TabStop=false};
        private readonly Panel commandsPage=new Panel {Name="settings-commands",BackColor=PanelTheme.Back,TabStop=false};
        private readonly Panel modesPage=new Panel {Name="settings-modes",BackColor=PanelTheme.Back,TabStop=false};
        private readonly Panel footer=new Panel {Name="settings-footer",BackColor=PanelTheme.Back};
        private readonly Panel commandList=new Panel {AutoScroll=true,BackColor=PanelTheme.Back,TabStop=false};
        private readonly Panel modeList=new Panel {AutoScroll=true,BackColor=PanelTheme.Back,TabStop=false};
        private readonly PanelButton save=new PanelButton("保存") {Primary=true};
        private readonly PanelButton cancel=new PanelButton("关闭");
        private readonly PanelButton keepEditing=new PanelButton("继续编辑") {Primary=true};
        private readonly PanelButton discardEditing=new PanelButton("放弃修改");
        private readonly PanelButton addCommand=new PanelButton("填入示例") {Ghost=true};
        private readonly PanelButton restoreDefault=new PanelButton("恢复默认") {Ghost=true};
        private readonly PanelButton saveEntry=new PanelButton("保存到列表");
        private readonly PanelButton addMode=new PanelButton("填入示例") {Ghost=true};
        private readonly PanelButton saveModeEntry=new PanelButton("保存到列表");
        private readonly PanelButton resetMode=new PanelButton("恢复默认") {Ghost=true};
        private readonly TextBox commandName=new EditorTextBox {BorderStyle=BorderStyle.None};
        private readonly TextBox commandBody=new EditorTextBox {BorderStyle=BorderStyle.None,Multiline=true};
        private readonly TextBox modeName=new EditorTextBox {BorderStyle=BorderStyle.None};
        private readonly TextBox modeBody=new EditorTextBox {BorderStyle=BorderStyle.None,Multiline=true};
        private readonly Label nameError=new Label {AutoSize=false,BackColor=Color.Transparent,ForeColor=PanelTheme.Error};
        private readonly Label instructionError=new Label {AutoSize=false,BackColor=Color.Transparent,ForeColor=PanelTheme.Error};
        private readonly Label modeNameError=new Label {AutoSize=false,BackColor=Color.Transparent,ForeColor=PanelTheme.Error};
        private readonly Label modeInstructionError=new Label {AutoSize=false,BackColor=Color.Transparent,ForeColor=PanelTheme.Error};
        private readonly ChromeButton close=new ChromeButton("close","关闭设置");
        private readonly Label heading;
        private readonly Label appVersion;
        private readonly PanelButton checkUpdates;
        private readonly PanelButton moreActions=new PanelButton("更多") {Ghost=true,AccessibleName="更多设置操作"};
        private readonly Func<WindowSettings,string> apply;
        private readonly Action<string> quickAction;
        private readonly Panel[] pages;
        private readonly int[] scrollPositions=new int[PageHeights.Length];
        private readonly string[] pageMessages=new string[PageHeights.Length];
        private int activePage=-1;
        private TrayMenu actionsMenu;
        private WindowSettings original;
        private static readonly string[][] Examples={
            new[]{"提炼要点","请从下面的材料提炼 3–5 个要点，用简短列表输出，不添加材料中没有的事实。"},
            new[]{"润色表达","请润色下面的文字，保持原意和语言，让表达更清楚、自然、简洁。"},
            new[]{"解释报错","请解释下面这段报错的含义和常见原因，并给出排查建议。"}
        };
        private List<PromptCommand> draft=new List<PromptCommand>();
        private ModeCatalog.Catalog modeDraft;
        private string pendingCloseAction,preCloseMessage;
        private bool commandsLoaded,commandsDirty,editorDirty,confirming;
        private bool modesDirty,modeEditorDirty;
        // Null = nothing loaded in the editor; a builtin id edits the prompt
        // override only; a custom id edits name+prompt.
        private string editingModeId;
        private bool editingModeCustom;
        private PromptCommand editing;
        private int exampleIndex;
        private float scale;
        private readonly WindowFrame frame=new WindowFrame();
        private SmoothFrame smoothFrame;
        private bool arranging;
        private bool closingApproved;
        private bool initialPlacementDone;
        private Control rememberedFocus;
        private Point rememberedScroll;
        private int rememberedSelectionStart,rememberedSelectionLength;
        private int sessionRestoreVersion;
        private Color mutedColor=PanelTheme.Muted;
        private Color errorColor=PanelTheme.Error;
        internal event Action<bool> ShortcutEntryChanged;
        internal bool ShortcutEntryFocused {get{return toggle.ContainsFocus||capture.ContainsFocus||screenshot.ContainsFocus;}}
        internal void ShowSessionError(string message){error.Text=message;}
        internal void OwnerResized() {
            int previous=original.Mode=="reading"?2:original.Mode=="compact"?1:0;
            original.Mode="custom";if(windowMode.SelectedIndex==previous)windowMode.SelectedIndex=0;
        }
        internal SettingsDialog(WindowSettings settings,Func<WindowSettings,string> apply,Action<string> quickAction=null,string openPage=null) {
            this.apply=apply;this.quickAction=quickAction;
            original=settings.Clone();toggle=new HotkeyBox(settings.ToggleKeys);capture=new HotkeyBox(settings.CaptureKeys);screenshot=new HotkeyBox(settings.ScreenshotKeys,true);
            toggle.AccessibleName="唤出 / 收起快捷键";capture.AccessibleName="选中文字取词快捷键";screenshot.AccessibleName="截图提问快捷键";
            using(var graphics=Graphics.FromHwnd(IntPtr.Zero))scale=graphics.DpiX/96f;
            Text=Brand.Name+" 设置";Font=PanelTheme.CompactFont();BackColor=PanelTheme.Back;ForeColor=PanelTheme.Ink;DoubleBuffered=true;
            FormBorderStyle=FormBorderStyle.None;MaximizeBox=false;MinimizeBox=false;ShowInTaskbar=false;StartPosition=FormStartPosition.Manual;
            AutoScaleMode=AutoScaleMode.None;ClientSize=new Size(S(DefaultWidth),S(DefaultHeight));Padding=Padding.Empty;
            Controls.Add(surface);
            heading=LabelAt(surface,"小窗设置",20,14,292,28,PanelTheme.HeadingSize,true);
            surface.Controls.Add(close);close.Click+=delegate{AttemptClose();};
            heading.MouseDown+=Drag;surface.MouseDown+=Drag;
            surface.Controls.Add(pageTabs);
            foreach(Control tab in pageTabs.Controls)tab.AccessibleRole=AccessibleRole.PageTab;
            surface.Controls.Add(body);surface.Controls.Add(footer);
            pages=new[]{windowPage,shortcutsPage,selectionPage,commandsPage,modesPage};
            for(int i=0;i<pages.Length;i++) {
                pages[i].Visible=false;
                pages[i].Size=new Size(S(DefaultWidth-40),S(PageHeights[i]));
                body.Controls.Add(pages[i]);
            }
            var keys=GeneralSection(shortcutsPage,"全局快捷键",0,174);
            KeyRow(keys,"唤出 / 收起",toggle,28);KeyRow(keys,"选中文字取词",capture,70);KeyRow(keys,"截图提问",screenshot,112);
            hint.Font=PanelTheme.CompactFont(PanelTheme.CaptionSize);hint.Text="点击录入；Tab 完成，Esc 取消。";Place(keys,hint,0,152,330,20);
            restoreDefault.Font=PanelTheme.CompactFont(PanelTheme.CaptionSize);restoreDefault.AccessibleName="恢复默认快捷键";tips.SetToolTip(restoreDefault,"回到 Ctrl+Space 与 Ctrl+Shift+D");Place(keys,restoreDefault,346,150,74,24);restoreDefault.Anchor=AnchorStyles.Top|AnchorStyles.Right;
            restoreDefault.Click+=delegate{
                toggle.ResetTo((int)(Keys.Control|Keys.Space));
                capture.ResetTo((int)(Keys.Control|Keys.D|Keys.Shift));screenshot.ResetTo(0);
                hint.ForeColor=PanelTheme.Muted;hint.Text="已恢复默认快捷键，保存后生效。";
            };
            restoreDefault.BringToFront();
            keys.Resize+=delegate{hint.Width=Math.Max(1,keys.ClientSize.Width-S(90));};
            toggle.FeedbackChanged+=RecordingFeedback;capture.FeedbackChanged+=RecordingFeedback;screenshot.FeedbackChanged+=RecordingFeedback;
            foreach(var input in new[]{toggle,capture,screenshot}) {
                input.Enter+=delegate{if(ShortcutEntryChanged!=null)ShortcutEntryChanged(true);};
                input.Leave+=delegate{if(IsHandleCreated&&!IsDisposed)BeginInvoke(new Action(delegate{if(!IsDisposed&&ShortcutEntryChanged!=null)ShortcutEntryChanged(ShortcutEntryFocused);}));};
                input.ExitCaptureRequested+=delegate{close.Focus();};
            }
            var behavior=GeneralSection(windowPage,"窗口行为",154,130);
            focus.Checked=settings.FocusOnOpen;Place(behavior,focus,0,26,420,32);focus.Anchor=AnchorStyles.Top|AnchorStyles.Left|AnchorStyles.Right;
            dock.Checked=settings.EdgeDockEnabled;Place(behavior,dock,0,64,420,32);dock.Anchor=AnchorStyles.Top|AnchorStyles.Left|AnchorStyles.Right;
            tips.SetToolTip(dock,"拖到屏幕左右边缘释放即收纳为标签，点击标签恢复。");
            hideMode.SelectedIndex=settings.HideToTrayOnToggle?1:0;GeneralChoice(behavior,"收起方式",hideMode,96);
            var selection=GeneralSection(selectionPage,"划词浮窗",0,90);
            automaticSelection.Checked=settings.AutomaticSelection==true;
            clipboardFallback.Checked=settings.SelectionClipboardFallback;
            clipboardFallback.Enabled=automaticSelection.Checked;
            automaticSelection.Click+=delegate{clipboardFallback.Enabled=automaticSelection.Checked;};
            Place(selection,automaticSelection,0,24,420,32);automaticSelection.Anchor=AnchorStyles.Top|AnchorStyles.Left|AnchorStyles.Right;
            Place(selection,clipboardFallback,0,58,420,32);clipboardFallback.Anchor=AnchorStyles.Top|AnchorStyles.Left|AnchorStyles.Right;
            tips.SetToolTip(clipboardFallback,"松开鼠标后尝试复制一次，若剪贴板仍是本次复制的内容，再恢复原内容。");
            var appearance=GeneralSection(windowPage,"外观",0,138);
            windowMode.SelectedIndex=settings.Mode=="reading"?2:settings.Mode=="compact"?1:0;GeneralChoice(appearance,"窗口尺寸",windowMode,26);
            themeChoice.SelectedIndex=settings.Theme=="dark"?2:settings.Theme=="light"?1:0;GeneralChoice(appearance,"主题",themeChoice,66);
            themeChoice.AccessibleName="界面主题";
            opacityChoice.SelectedIndex=settings.OpacityPercent==70?2:settings.OpacityPercent==85?1:0;
            opacityChoice.AccessibleName="主小窗不透明度";GeneralChoice(appearance,"不透明度",opacityChoice,106);
            foreach(var choice in new[]{windowMode,themeChoice,opacityChoice,hideMode})
                choice.SelectedIndexChanged+=delegate{ClearSavedMessage();};
            foreach(var setting in new[]{focus,dock,automaticSelection,clipboardFallback})
                setting.Click+=delegate{ClearSavedMessage();};
            appVersion=LabelAt(surface,"v"+System.Diagnostics.FileVersionInfo.GetVersionInfo(System.Reflection.Assembly.GetExecutingAssembly().Location).ProductVersion,116,17,82,24,PanelTheme.CaptionSize,false);appVersion.ForeColor=PanelTheme.Muted;
            checkUpdates=new PanelButton("检查更新") {Ghost=true,AccessibleName="检查正式版本更新",Enabled=quickAction!=null};
            surface.Controls.Add(checkUpdates);surface.Controls.Add(moreActions);
            checkUpdates.Click+=delegate{if(quickAction!=null)quickAction("updates");};
            moreActions.Enabled=quickAction!=null;moreActions.Click+=delegate{ShowActionsMenu();};
            BuildCommandsPage();
            BuildModesPage();
            error.Font=PanelTheme.CompactFont(PanelTheme.CaptionSize);footer.Controls.Add(error);
            error.TextChanged+=delegate{error.ForeColor=error.Text==SavedMessage?PanelTheme.Muted:PanelTheme.Error;};
            footer.Controls.Add(keepEditing);footer.Controls.Add(discardEditing);
            footer.Controls.Add(cancel);footer.Controls.Add(save);
            save.Click+=delegate{SaveActivePage();};
            cancel.Click+=delegate{AttemptClose();};
            keepEditing.Click+=delegate{ContinueEditing();};
            discardEditing.Click+=delegate{CloseAndRoute(pendingCloseAction);};
            Shown+=delegate {
                if(initialPlacementDone)return;
                initialPlacementDone=true;
                PositionAtOwner();Arrange();
                close.Focus();
                // Moving to the owner's monitor can deliver WM_DPICHANGED.
                // Center again with the settled physical size, only on first open.
                int version=sessionRestoreVersion;
                if(Owner!=null)BeginInvoke(new Action(delegate{if(!IsDisposed&&Visible&&version==sessionRestoreVersion)PositionAtOwner();}));
            };
            body.Layout+=delegate{ArrangeContent();};surface.Resize+=delegate{Arrange();};
            Controls.Add(frame);smoothFrame=new SmoothFrame(this,scale,delegate{frame.UpdateShape(this,scale,smoothFrame.Ready);},false);
            pageTabs.SelectedIndex=(int)(openPage=="commands"?Page.Commands:openPage=="modes"?Page.Modes:Page.Window);
            pageTabs.SelectedIndexChanged+=delegate{ActivatePage();};
            ActivatePage();
            Arrange();frame.UpdateShape(this,scale);
            Resize+=delegate{if(smoothFrame!=null)smoothFrame.SyncOwner();frame.UpdateShape(this,scale,smoothFrame!=null&&smoothFrame.Ready);};
            ResizeBegin+=delegate{smoothFrame.BeginInteractiveResize();};ResizeEnd+=delegate{smoothFrame.EndInteractiveResize();};
        }
        // ----- commands page -----
        private readonly ToolTip tips=new ToolTip();
        private void BuildCommandsPage() {
            var intro=LabelAt(commandsPage,"选中网页文字后，这些指令会出现在取词栏的指令菜单里。",0,0,420,18,PanelTheme.CaptionSize,false);intro.ForeColor=PanelTheme.Muted;
            var intro2=LabelAt(commandsPage,"内置翻译、解释、提问不可修改；在下方新增自己的指令。",0,17,420,16,PanelTheme.CaptionSize,false);intro2.ForeColor=PanelTheme.Muted;
            Place(commandsPage,commandList,0,36,420,106);commandList.Anchor=AnchorStyles.Top|AnchorStyles.Left|AnchorStyles.Right;
            commandList.Resize+=delegate{RenderCommandList();};
            BuildEditorCard(commandsPage,168,commandName,commandBody,nameError,instructionError,"指令","新增或编辑指令");
            BuildEditorActions(commandsPage,382,addCommand,saveEntry);
            addCommand.Click+=delegate{
                editing=null;var example=Examples[exampleIndex++%Examples.Length];
                commandName.Text=example[0];commandBody.Text=example[1];
                editorDirty=true;ClearFieldErrors();FocusEditor(commandName);
            };
            saveEntry.Click+=delegate{SaveEntry();};
            commandName.TextChanged+=delegate{editorDirty=true;ClearSavedMessage();};
            commandBody.TextChanged+=delegate{editorDirty=true;ClearSavedMessage();};
            tips.SetToolTip(addCommand,"用示例预填下面的表单");
            tips.SetToolTip(saveEntry,"校验并加入上面的列表；点右下「保存指令」才写入文件生效");
        }
        private void BuildEditorCard(Panel page,int y,TextBox name,TextBox body,Label nameError,Label bodyError,string bodyLabelText,string formTitle) {
            LabelAt(page,formTitle,0,y-24,420,20,PanelTheme.BodySize,true);
            LabelAt(page,"名称",0,y,420,18,PanelTheme.BodySize,false);
            InputWell(page,name,0,y+22,420,PanelTheme.CompactInputHeight,false);
            Place(page,nameError,0,y+58,420,16);
            LabelAt(page,bodyLabelText,0,y+78,420,18,PanelTheme.BodySize,false);
            InputWell(page,body,0,y+100,420,88,true);
            Place(page,bodyError,0,y+190,420,16);
        }
        private void BuildEditorActions(Panel page,int y,params PanelButton[] buttons) {
            var actions=new Panel {BackColor=PanelTheme.Back,TabStop=false};
            Place(page,actions,0,y,420,PanelTheme.CompactControlHeight);
            foreach(var button in buttons)actions.Controls.Add(button);
            Action arrange=delegate {
                int gap=S(8),width=Math.Min(S(110),Math.Max(1,(actions.ClientSize.Width-gap*(buttons.Length-1))/buttons.Length));
                for(int index=0;index<buttons.Length;index++)buttons[index].SetBounds(index*(width+gap),0,width,actions.ClientSize.Height);
            };
            actions.Resize+=delegate{arrange();};arrange();
        }
        // One input field: parent surface, click-to-focus, one accent outline
        // while focused. Read-only boxes still focus so their text stays
        // copyable.
        private InputPanel InputWell(Control parent,TextBox box,int x,int y,int w,int h,bool multiline) {
            var frame=new InputPanel {TabStop=false,BackColor=parent.BackColor};Place(parent,frame,x,y,w,h);
            box.Font=PanelTheme.CompactFont();box.BackColor=parent.BackColor;box.ForeColor=PanelTheme.Ink;frame.Controls.Add(box);
            Action arrange=multiline
                ?(Action)delegate{box.SetBounds(S(8),S(6),Math.Max(1,frame.Width-S(16)),Math.Max(1,frame.Height-S(12)));}
                :delegate{box.SetBounds(S(8),Math.Max(0,(frame.Height-box.PreferredHeight)/2),Math.Max(1,frame.Width-S(16)),box.PreferredHeight);};
            frame.Resize+=delegate{arrange();};arrange();
            frame.Click+=delegate{box.Focus();};
            box.Enter+=delegate{frame.Accent=true;};
            box.Leave+=delegate{frame.Accent=false;};
            return frame;
        }
        private void RenderCommandList() {
            if(commandList==null)return;
            commandList.SuspendLayout();
            foreach(Control row in commandList.Controls.Cast<Control>().ToArray())row.Dispose();
            commandList.Controls.Clear();
            int width=Math.Max(1,commandList.ClientSize.Width),y=0;
            foreach(var builtin in PromptCatalog.Builtins) {
                var label=RowLabel(builtin.Name+"（内置）",width);commandList.Controls.Add(label);label.SetBounds(S(8),y,Math.Max(1,width-S(16)),S(24));y+=S(26);
            }
            y+=S(4);
            foreach(var item in draft) {
                var captured=item;
                var label=RowLabel(captured.Name,width);commandList.Controls.Add(label);label.SetBounds(S(8),y+2,width-S(120),S(24));
                RowAction(commandList,"编辑",width-S(108),y,delegate{editing=captured;commandName.Text=captured.Name;commandBody.Text=captured.Instruction;editorDirty=false;ClearFieldErrors();FocusEditor(commandName);});
                RowAction(commandList,"删除",width-S(54),y,delegate{draft.Remove(captured);commandsDirty=true;ClearSavedMessage();if(editing==captured){editing=null;ClearEditor();}RenderCommandList();});
                y+=S(30);
            }
            if(draft.Count==0) {
                var empty=RowLabel("还没有自定义指令",width);empty.ForeColor=PanelTheme.Muted;commandList.Controls.Add(empty);empty.SetBounds(S(8),y,Math.Max(1,width-S(16)),S(24));y+=S(26);
            }
            commandList.ResumeLayout();
        }
        private Label RowLabel(string text,int width) {
            return new Label{Text=text,Font=PanelTheme.CompactFont(PanelTheme.BodySize),ForeColor=PanelTheme.Ink,BackColor=Color.Transparent,TextAlign=ContentAlignment.MiddleLeft,AutoEllipsis=true};
        }
        // Compact ghost action pinned to the right edge of a list row.
        private PanelButton RowAction(Panel list,string text,int right,int y,Action onClick) {
            var button=new PanelButton(text) {Ghost=true};button.Font=PanelTheme.CompactFont(PanelTheme.CaptionSize);
            button.Click+=delegate{onClick();};
            list.Controls.Add(button);button.SetBounds(right,y,S(48),S(26));return button;
        }
        private void SaveEntry() {
            string name=PromptCatalog.ValidateName(commandName.Text,PromptCatalog.Builtins.Concat(draft),editing);
            string body=PromptCatalog.ValidateInstruction(commandBody.Text);
            nameError.Text=name??"";instructionError.Text=body??"";
            if(name!=null){commandName.Focus();return;}
            if(body!=null){commandBody.Focus();return;}
            if(editing==null&&draft.Count>=PromptCatalog.MaxCommands){error.Text="自定义指令最多 20 条，请先删除再新增。";return;}
            if(editing==null) {
                var created=new PromptCommand{Id=PromptCatalog.NewId(),Name=commandName.Text.Trim(),Instruction=commandBody.Text.Trim(),BuiltinIndex=-1};
                draft.Add(created);editing=created;
            } else { editing.Name=commandName.Text.Trim();editing.Instruction=commandBody.Text.Trim(); }
            commandsDirty=true;editorDirty=false;error.Text="";
            RenderCommandList();
        }
        private void SaveCommands() {
            if(editorDirty){SaveEntry();if(editorDirty)return;}
            string failure=PromptCatalog.Save(draft);
            if(failure!=null){error.Text=failure;return;}
            commandsDirty=false;editorDirty=false;error.Text=SavedMessage;
            if(quickAction!=null)quickAction("commands");
        }
        private void LoadDraft() {
            var catalog=PromptCatalog.Load();
            draft=catalog.Commands.Where(c=>c.Custom).ToList();
            commandsLoaded=true;
            pageMessages[(int)Page.Commands]=catalog.Error;
            RenderCommandList();
        }
        private void ClearEditor(){commandName.Text="";commandBody.Text="";editorDirty=false;ClearFieldErrors();}
        private void ClearFieldErrors(){nameError.Text="";instructionError.Text="";}
        private bool RecordingShortcut {get{return toggle.Recording||capture.Recording||screenshot.Recording;}}
        private WindowSettings ReadSettingsDraft() {
            var next=original.Clone();
            next.ToggleKeys=toggle.Combination;
            next.CaptureKeys=capture.Combination;
            next.ScreenshotKeys=screenshot.Combination;
            next.FocusOnOpen=focus.Checked;
            next.EdgeDockEnabled=dock.Checked;
            next.HideToTrayOnToggle=hideMode.SelectedIndex==1;
            next.OpacityPercent=opacityChoice.SelectedIndex==2?70:opacityChoice.SelectedIndex==1?85:100;
            next.AutomaticSelection=automaticSelection.Checked;
            next.SelectionClipboardFallback=clipboardFallback.Checked;
            next.Mode=windowMode.SelectedIndex==2?"reading":windowMode.SelectedIndex==1?"compact":"custom";
            next.Theme=themeChoice.SelectedIndex==2?"dark":themeChoice.SelectedIndex==1?"light":"auto";
            return next;
        }
        private string UnsavedArea() {
            if(commandsDirty||editorDirty)return "快捷指令";
            if(modesDirty||modeEditorDirty)return "聊天模式";
            var next=ReadSettingsDraft();
            if(next.AutomaticSelection!=(original.AutomaticSelection==true)||next.SelectionClipboardFallback!=original.SelectionClipboardFallback)
                return "划词设置";
            if(next.ToggleKeys!=original.ToggleKeys||next.CaptureKeys!=original.CaptureKeys||next.ScreenshotKeys!=original.ScreenshotKeys)
                return "快捷键设置";
            if(next.OpacityPercent!=original.OpacityPercent||next.FocusOnOpen!=original.FocusOnOpen||next.EdgeDockEnabled!=original.EdgeDockEnabled||
                next.HideToTrayOnToggle!=original.HideToTrayOnToggle||next.Mode!=original.Mode||next.Theme!=original.Theme)
                return "窗口设置";
            return null;
        }
        internal string UpdateBlockReason {
            get {
                if(RecordingShortcut)return "请先完成或取消设置中的快捷键录入，再安装更新。";
                var area=UnsavedArea();
                return area==null?null:area+"有未保存的修改，请先保存或放弃修改，再安装更新。";
            }
        }
        // ----- modes page -----
        private void BuildModesPage() {
            var intro=LabelAt(modesPage,"内置模式可改提示词，也可新增自己的模式；普通对话不加任务提示词。",0,0,420,18,PanelTheme.CaptionSize,false);intro.ForeColor=PanelTheme.Muted;
            // 196 DIP fits ordinary + all five builtins (24/28-row rhythm)
            // without scrolling, so the default view never shows the
            // unthemed system scrollbar.
            Place(modesPage,modeList,0,22,420,196);modeList.Anchor=AnchorStyles.Top|AnchorStyles.Left|AnchorStyles.Right;
            modeList.Resize+=delegate{RenderModeList();};
            BuildEditorCard(modesPage,248,modeName,modeBody,modeNameError,modeInstructionError,"提示词","新增或编辑模式");
            modeName.AccessibleName="模式名称";modeBody.AccessibleName="模式提示词";
            BuildEditorActions(modesPage,462,addMode,saveModeEntry,resetMode);
            addMode.Click+=delegate{
                editingModeId=null;editingModeCustom=true;
                modeName.ReadOnly=false;modeName.Text="我的模式";modeBody.Text="请把下面的内容改写成口语化的中文，保留原意和所有事实，语气自然。";
                modeEditorDirty=true;ClearModeFieldErrors();UpdateModeEditorState();FocusEditor(modeName);
            };
            saveModeEntry.Click+=delegate{SaveModeEntry();};
            resetMode.Click+=delegate{
                if(editingModeId==null||editingModeCustom||!modeDraft.Overrides.ContainsKey(editingModeId))return;
                modeDraft.Overrides.Remove(editingModeId);modesDirty=true;modeEditorDirty=false;
                modeBody.Text=ChatModes.All.First(m=>m.Id==editingModeId).Instruction;
                ClearModeFieldErrors();UpdateModeEditorState();RenderModeList();
            };
            modeName.TextChanged+=delegate{modeEditorDirty=true;ClearSavedMessage();};
            modeBody.TextChanged+=delegate{modeEditorDirty=true;ClearSavedMessage();};
            tips.SetToolTip(addMode,"用示例预填下面的表单，开始一个新模式");
            tips.SetToolTip(saveModeEntry,"校验并加入上面的列表；点右下「保存模式」才写入文件生效");
            tips.SetToolTip(resetMode,"把内置模式的提示词恢复为出厂文案");
            UpdateModeEditorState();
        }
        private void RenderModeList() {
            // A resize can arrive before the modes page was ever opened (a
            // DPI change rescales every child of the body), and the draft
            // only loads when the page activates. Skip until then instead
            // of throwing mid-layout, which would leave controls unpainted.
            if(modeList==null||modeDraft==null)return;
            modeList.SuspendLayout();
            foreach(Control row in modeList.Controls.Cast<Control>().ToArray())row.Dispose();
            modeList.Controls.Clear();
            int width=Math.Max(1,modeList.ClientSize.Width),y=0;
            var normal=RowLabel("普通对话（内置）",width);normal.ForeColor=PanelTheme.Muted;modeList.Controls.Add(normal);normal.SetBounds(S(8),y,Math.Max(1,width-S(16)),S(24));y+=S(24);
            foreach(var builtin in ChatModes.All) {
                if(builtin.Id=="normal")continue;
                string id=builtin.Id;
                bool overridden=modeDraft.Overrides.ContainsKey(id);
                var label=RowLabel(builtin.Name+(overridden?"（内置 · 已自定义）":"（内置）"),width);modeList.Controls.Add(label);
                label.SetBounds(S(8),y+2,width-S(120),S(24));
                PinModeAction(id,builtin.Name,width-S(108),y);
                RowAction(modeList,"编辑",width-S(54),y,delegate{EditBuiltinMode(id);});
                y+=S(28);
            }
            y+=S(4);
            foreach(var item in modeDraft.Custom) {
                var captured=item;
                var label=RowLabel(captured.Name,width);modeList.Controls.Add(label);label.SetBounds(S(8),y+2,width-S(174),S(24));
                PinModeAction(captured.Id,captured.Name,width-S(162),y);
                RowAction(modeList,"编辑",width-S(108),y,delegate{EditCustomMode(captured);});
                RowAction(modeList,"删除",width-S(54),y,delegate{
                    modeDraft.Custom.Remove(captured);modesDirty=true;
                    ClearSavedMessage();
                    modeDraft.QuickModes.Remove(captured.Id);
                    if(modeDraft.QuickModes.Count==0)modeDraft.QuickModes.Add("question");
                    if(editingModeId==captured.Id)ClearModeEditor();
                    RenderModeList();
                });
                y+=S(28);
            }
            if(modeDraft.Custom.Count==0) {
                var empty=RowLabel("还没有自定义模式",width);empty.ForeColor=PanelTheme.Muted;modeList.Controls.Add(empty);empty.SetBounds(S(8),y,Math.Max(1,width-S(16)),S(24));y+=S(24);
            }
            modeList.ResumeLayout();
        }
        private void PinModeAction(string id,string name,int x,int y) {
            bool pinned=modeDraft.QuickModes.Contains(id);
            var button=RowAction(modeList,pinned?"已置顶":"置顶",x,y,delegate{
                if(pinned) {
                    if(modeDraft.QuickModes.Count==1){error.Text="划词浮窗至少保留一个模式。";return;}
                    modeDraft.QuickModes.Remove(id);
                } else {
                    if(modeDraft.QuickModes.Count>=ModeCatalog.MaxQuickModes){error.Text="划词浮窗最多置顶 4 个模式。";return;}
                    modeDraft.QuickModes.Add(id);
                }
                modesDirty=true;error.Text="";RenderModeList();
            });
            button.AccessibleName=(pinned?"取消在划词浮窗置顶":"在划词浮窗置顶")+name;
            tips.SetToolTip(button,button.AccessibleName);
        }
        // Loading an editor must not leave WinForms first-focus select-all active.
        // Apply after Focus; explicit mouse selection and Ctrl+A remain native.
        private static void FocusEditor(TextBox editor){editor.Focus();editor.Select(editor.TextLength,0);}
        private void EditBuiltinMode(string id) {
            editingModeId=id;editingModeCustom=false;
            var builtin=ChatModes.All.First(m=>m.Id==id);
            string instruction;
            modeName.ReadOnly=true;modeName.Text=builtin.Name;
            modeBody.Text=modeDraft.Overrides.TryGetValue(id,out instruction)?instruction:builtin.Instruction;
            modeEditorDirty=false;ClearModeFieldErrors();UpdateModeEditorState();FocusEditor(modeBody);
        }
        private void EditCustomMode(CustomChatMode item) {
            editingModeId=item.Id;editingModeCustom=true;
            modeName.ReadOnly=false;modeName.Text=item.Name;modeBody.Text=item.Instruction;
            modeEditorDirty=false;ClearModeFieldErrors();UpdateModeEditorState();FocusEditor(modeName);
        }
        private void UpdateModeEditorState() {
            // A locked builtin name keeps the shared outline and reads muted.
            modeName.ForeColor=modeName.ReadOnly?PanelTheme.Muted:PanelTheme.Ink;
            resetMode.Enabled=editingModeId!=null&&!editingModeCustom&&modeDraft!=null&&modeDraft.Overrides.ContainsKey(editingModeId);
        }
        private void SaveModeEntry() {
            if(editingModeId==null&&!editingModeCustom){if(!modeEditorDirty)return;editingModeCustom=true;}
            string instruction=ModeCatalog.ValidateInstruction(modeBody.Text);
            if(!editingModeCustom) {
                // Builtin modes keep their name; only the prompt is editable.
                modeNameError.Text="";
                modeInstructionError.Text=instruction??"";
                if(instruction!=null){modeBody.Focus();return;}
                var builtin=ChatModes.All.First(m=>m.Id==editingModeId);
                if(modeBody.Text.Trim()==builtin.Instruction.Trim())modeDraft.Overrides.Remove(editingModeId);
                else modeDraft.Overrides[editingModeId]=modeBody.Text.Trim();
                modesDirty=true;modeEditorDirty=false;error.Text="";
                RenderModeList();UpdateModeEditorState();return;
            }
            var self=editingModeId==null?null:modeDraft.Custom.FirstOrDefault(c=>c.Id==editingModeId);
            string name=ModeCatalog.ValidateName(modeName.Text,modeDraft.Custom,self);
            modeNameError.Text=name??"";modeInstructionError.Text=instruction??"";
            if(name!=null){modeName.Focus();return;}
            if(instruction!=null){modeBody.Focus();return;}
            if(self==null) {
                if(modeDraft.Custom.Count>=ModeCatalog.MaxCustomModes){error.Text="自定义模式最多 "+ModeCatalog.MaxCustomModes+" 个，请先删除再新增。";return;}
                var created=new CustomChatMode{Id=ModeCatalog.NewId(),Name=modeName.Text.Trim(),Instruction=modeBody.Text.Trim()};
                modeDraft.Custom.Add(created);editingModeId=created.Id;
            } else { self.Name=modeName.Text.Trim();self.Instruction=modeBody.Text.Trim(); }
            modesDirty=true;modeEditorDirty=false;error.Text="";
            RenderModeList();UpdateModeEditorState();
        }
        private void SaveModes() {
            if(modeEditorDirty){SaveModeEntry();if(modeEditorDirty)return;}
            string failure=ModeCatalog.Save(modeDraft);
            if(failure!=null){error.Text=failure;return;}
            modesDirty=false;modeEditorDirty=false;error.Text=SavedMessage;
            if(quickAction!=null)quickAction("modes");
        }
        private void ClearModeEditor(){editingModeId=null;editingModeCustom=false;modeName.ReadOnly=false;modeName.Text="";modeBody.Text="";modeEditorDirty=false;ClearModeFieldErrors();UpdateModeEditorState();}
        private void ClearModeFieldErrors(){modeNameError.Text="";modeInstructionError.Text="";}
        private void ActivatePage() {
            body.SuspendLayout();
            if(activePage>=0) {
                scrollPositions[activePage]=-body.AutoScrollPosition.Y;
                pageMessages[activePage]=error.Text==SavedMessage?null:error.Text;
                pages[activePage].Hide();
            }
            body.AutoScrollPosition=Point.Empty;
            activePage=pageTabs.SelectedIndex;
            if((Page)activePage==Page.Commands&&!commandsLoaded)LoadDraft();
            if((Page)activePage==Page.Modes&&modeDraft==null) {
                modeDraft=ModeCatalog.Load();
                pageMessages[activePage]=modeDraft.Error;
                RenderModeList();
            }
            pages[activePage].Show();
            error.Text=pageMessages[activePage]??"";
            body.ResumeLayout(true);
            UpdateFooterButtons();
            body.AutoScrollPosition=new Point(0,scrollPositions[activePage]);
            pages[activePage].Invalidate(true);
        }
        private void SaveActivePage() {
            if((Page)activePage==Page.Commands){SaveCommands();return;}
            if((Page)activePage==Page.Modes){SaveModes();return;}
            if(RecordingShortcut){hint.Text="请先完成或取消快捷键录入。";return;}
            var next=ReadSettingsDraft();
            var validation=HotkeyBindings.Validate(next.ToggleKeys,next.CaptureKeys,next.ScreenshotKeys);
            if(validation!=null){error.Text=validation+" 可在「快捷键」修改。";return;}
            string failure=apply(next);
            if(failure!=null){error.Text=failure;return;}
            original=next.Clone();
            error.Text=SavedMessage;
        }
        private void ClearSavedMessage() {
            if(error.Text==SavedMessage)error.Text="";
        }
        private void ShowActionsMenu() {
            if(actionsMenu!=null)actionsMenu.Dispose();
            actionsMenu=new TrayMenu(scale);
            actionsMenu.AddAction("使用帮助",delegate{AttemptClose("help");});
            actionsMenu.AddAction("反馈",delegate{AttemptClose("feedback");});
            actionsMenu.AddDivider();
            actionsMenu.AddAction("刷新页面",delegate{AttemptClose("refresh");});
            actionsMenu.AddAction("粘贴导入",delegate{AttemptClose("import");});
            actionsMenu.Show(moreActions.PointToScreen(new Point(moreActions.Width-actionsMenu.Width,moreActions.Height+S(4))));
        }
        private void AttemptClose(string action=null) {
            if(confirming)return;
            var area=UnsavedArea();
            if(area!=null){ConfirmClose(action);return;}
            CloseAndRoute(action);
        }
        private void ConfirmClose(string action) {
            if(actionsMenu!=null)actionsMenu.Close();
            preCloseMessage=error.Text;
            pendingCloseAction=action;
            confirming=true;
            error.Text="有未保存的修改，关闭将放弃所有页签草稿。";
            UpdateFooterButtons();
            keepEditing.Focus();
        }
        private void ContinueEditing() {
            confirming=false;
            pendingCloseAction=null;
            error.Text=preCloseMessage;
            UpdateFooterButtons();
            save.Focus();
        }
        private void CloseAndRoute(string action) {
            closingApproved=true;
            DialogResult=DialogResult.Cancel;
            Close();
            if(!IsDisposed&&Visible){closingApproved=false;return;}
            if(action!=null&&quickAction!=null)quickAction(action);
        }
        private void UpdateFooterButtons() {
            bool commands=(Page)activePage==Page.Commands,modes=(Page)activePage==Page.Modes;
            save.Text=commands?"保存指令":modes?"保存模式":"保存";
            UpdateSaveAvailability();
            save.Visible=cancel.Visible=!confirming;
            keepEditing.Visible=discardEditing.Visible=confirming;
            pageTabs.Enabled=body.Enabled=!confirming;
            checkUpdates.Enabled=moreActions.Enabled=!confirming&&quickAction!=null;
            Arrange();
        }
        private void UpdateSaveAvailability() {
            save.Enabled=(Page)activePage!=Page.Shortcuts||
                HotkeyBindings.Validate(toggle.Combination,capture.Combination,screenshot.Combination)==null;
        }
        // ----- shared layout -----
        private void PositionAtOwner() {
            OwnedWindowPlacement.Center(this,scale);
        }
        internal static Rectangle FitBounds(Rectangle bounds,Rectangle area,float dpiScale) {
            return OwnedWindowPlacement.FitBounds(bounds,area,dpiScale);
        }
        // Test builds compile without the generated Version.g.cs, so 0.0.0 stays unsuffixed.
        internal static string VersionSuffix() {
            var version=System.Reflection.Assembly.GetExecutingAssembly().GetName().Version;
            return version!=null&&version.Major>0 ? " · v"+version.ToString(3) : "";
        }
        private void RecordingFeedback(object sender,EventArgs e) {
            var box=(HotkeyBox)sender;string validation=HotkeyBindings.Validate(toggle.Combination,capture.Combination,screenshot.Combination);
            hint.Text=validation??box.Feedback;hint.ForeColor=validation!=null||box.Invalid?PanelTheme.Error:PanelTheme.Muted;
            tips.SetToolTip(hint,hint.Text);
            if((Page)activePage==Page.Shortcuts&&!confirming)error.Text="";
            UpdateSaveAvailability();
        }
        private void Arrange() {
            if(arranging)return;arranging=true;
            try {
                int width=Math.Max(1,surface.ClientSize.Width-S(40));
                heading.SetBounds(S(20),S(14),Math.Min(S(96),Math.Max(1,surface.Width-S(210))),S(28));
                appVersion.Visible=surface.Width>=S(398);
                appVersion.SetBounds(S(116),S(17),S(82),S(24));
                checkUpdates.SetBounds(surface.Width-S(200),S(14),S(82),S(28));
                moreActions.SetBounds(surface.Width-S(114),S(14),S(54),S(28));
                close.SetBounds(surface.Width-S(52),S(14),S(32),S(28));
                pageTabs.SetBounds(S(20),S(52),width,S(36));
                footer.SetBounds(S(20),surface.Height-S(FooterHeight),width,S(FooterHeight));
                body.SetBounds(S(20),S(BodyTop),width,Math.Max(1,footer.Top-S(BodyTop)));
                error.SetBounds(0,0,width,S(24));
                int buttonTop=S(26),buttonHeight=S(PanelTheme.CompactControlHeight);
                int primaryWidth=S(90),secondaryWidth=S(84),right=footer.ClientSize.Width;
                var primary=confirming?keepEditing:save;
                var secondary=confirming?discardEditing:cancel;
                primary.SetBounds(right-primaryWidth,buttonTop,primaryWidth,buttonHeight);
                secondary.SetBounds(right-primaryWidth-S(8)-secondaryWidth,buttonTop,secondaryWidth,buttonHeight);
            }finally{arranging=false;}
            ArrangeContent();
        }
        private void ArrangeContent() {
            if(arranging||activePage<0)return;
            arranging=true;
            try {
                var page=pages[activePage];
                int height=S(PageHeights[activePage]);
                body.AutoScrollMinSize=new Size(0,height);
                // Reserve the vertical gutter even on the first layout after
                // switching from a page that did not have a scrollbar.
                int gutter=height>body.Height?Math.Max(body.Width-body.ClientSize.Width,SystemInformation.VerticalScrollBarWidth):0;
                page.SetBounds(0,body.AutoScrollPosition.Y,Math.Max(1,body.Width-gutter),height);
                // Size the rows explicitly. Right anchors under AutoScroll can
                // corrupt their bounds when a page is already scrolled (BUG-017).
                foreach(Control row in page.Controls)row.Width=Math.Max(1,page.ClientSize.Width-row.Left);
            }finally{arranging=false;}
        }
        private int S(int value){return Math.Max(1,(int)Math.Round(value*scale));}
        internal void ApplyDpi(float value,Rectangle bounds) {
            if(value<=0)return;
            float ratio=value/scale;
            int scroll=-body.AutoScrollPosition.Y;
            body.AutoScrollPosition=Point.Empty;
            for(int i=0;i<scrollPositions.Length;i++)scrollPositions[i]=(int)Math.Round(scrollPositions[i]*ratio);
            scale=value;
            surface.Scale(new SizeF(ratio,ratio));
            Bounds=FitBounds(bounds,Screen.FromRectangle(bounds).WorkingArea,scale);
            if(smoothFrame!=null)smoothFrame.UpdateScale(value);
            Arrange();
            body.AutoScrollPosition=new Point(0,(int)Math.Round(scroll*ratio));
            frame.UpdateShape(this,scale,smoothFrame!=null&&smoothFrame.Ready);
        }
        internal void ApplyTheme() {
            RefreshColors(this);
            mutedColor=PanelTheme.Muted;errorColor=PanelTheme.Error;
            if(actionsMenu!=null)actionsMenu.Close();
            if(smoothFrame!=null)smoothFrame.InvalidateTheme();
            Invalidate(true);
        }
        private void RefreshColors(Control control) {
            if(control.BackColor!=Color.Transparent)control.BackColor=PanelTheme.Back;
            control.ForeColor=control.ForeColor==mutedColor?PanelTheme.Muted:control.ForeColor==errorColor?PanelTheme.Error:PanelTheme.Ink;
            foreach(Control child in control.Controls)RefreshColors(child);
        }
        protected override void WndProc(ref Message m) {
            if(m.Msg==0x2e0){ApplyDpi(WindowDpi.MessageScale(m.WParam),WindowDpi.Suggested(m.LParam));m.Result=IntPtr.Zero;return;}
            base.WndProc(ref m);
        }
        protected override void OnFormClosing(FormClosingEventArgs e) {
            base.OnFormClosing(e);
            if(e.Cancel||closingApproved||(e.CloseReason!=CloseReason.UserClosing&&e.CloseReason!=CloseReason.TaskManagerClosing))return;
            var area=UnsavedArea();
            if(area!=null) {
                e.Cancel=true;DialogResult=DialogResult.None;
                if(!confirming)ConfirmClose(null);
            }
        }
        protected override bool ProcessDialogKey(Keys keyData) {
            if(keyData!=Keys.Escape)return base.ProcessDialogKey(keyData);
            if(confirming)ContinueEditing();else AttemptClose();
            return true;
        }
        private void Place(Control parent,Control child,int x,int y,int w,int h){child.SetBounds(S(x),S(y),S(w),S(h));parent.Controls.Add(child);}
        internal void SuspendForToggle() {
            sessionRestoreVersion++;
            if(actionsMenu!=null)actionsMenu.Close();
            rememberedFocus=ActiveControl;rememberedScroll=body.AutoScrollPosition;
            var text=rememberedFocus as TextBoxBase;
            if(text!=null){rememberedSelectionStart=text.SelectionStart;rememberedSelectionLength=text.SelectionLength;}
            Hide();
        }
        internal void RestoreAfterToggle(Form owner) {
            if(!Visible)Show(owner);WindowState=FormWindowState.Normal;
            Bounds=FitBounds(Bounds,Screen.FromControl(this).WorkingArea,scale);
            int version=++sessionRestoreVersion;
            // Owner restoration queues native activation messages. Restore the
            // editor after those messages so activation cannot reset selection.
            BeginInvoke(new Action(delegate {
                if(IsDisposed||!Visible||version!=sessionRestoreVersion)return;
                Activate();Native.SetForegroundWindow(Handle);
                if(rememberedFocus!=null&&!rememberedFocus.IsDisposed&&rememberedFocus.CanFocus){rememberedFocus.Focus();var text=rememberedFocus as TextBoxBase;if(text!=null)text.Select(Math.Min(rememberedSelectionStart,text.TextLength),Math.Min(rememberedSelectionLength,Math.Max(0,text.TextLength-rememberedSelectionStart)));}
                body.AutoScrollPosition=new Point(-rememberedScroll.X,-rememberedScroll.Y);
            }));
        }
        private Label LabelAt(Control parent,string text,int x,int y,int w,int h,float size,bool bold) {
            // Transparent so labels sit on whatever surface they decorate —
            // an opaque page-colored label reads as a foreign patch on cards.
            // Right anchors stay off the scrollable subpages: anchoring plus
            // a nonzero AutoScrollPosition is the documented WinForms
            // corruption that mangles child rectangles into slivers
            // (BUG-017).
            var label=new Label {Text=text,Font=PanelTheme.CompactFont(size,bold),ForeColor=PanelTheme.Ink,BackColor=Color.Transparent,TextAlign=ContentAlignment.MiddleLeft};Place(parent,label,x,y,w,h);return label;
        }
        private void KeyRow(Control parent,string label,HotkeyBox box,int y) {
            LabelAt(parent,label,0,y,112,34,PanelTheme.BodySize,false);
            var keyFrame=new InputPanel {TabStop=false,BackColor=parent.BackColor};parent.Controls.Add(keyFrame);keyFrame.Cursor=Cursors.Hand;
            box.Font=PanelTheme.CompactFont();box.TextAlign=HorizontalAlignment.Left;box.BackColor=parent.BackColor;keyFrame.Controls.Add(box);keyFrame.Click+=delegate{box.Focus();box.BeginCapture();};
            Action arrange=delegate{keyFrame.SetBounds(S(124),S(y),Math.Max(1,parent.ClientSize.Width-S(124)),S(34));box.SetBounds(S(12),Math.Max(0,(keyFrame.Height-box.PreferredHeight)/2),Math.Max(1,keyFrame.Width-S(24)),box.PreferredHeight);};
            parent.Resize+=delegate{arrange();};arrange();
            box.Enter+=delegate{keyFrame.Accent=true;};box.Leave+=delegate{keyFrame.Accent=false;};
        }
        private Panel GeneralSection(Panel page,string title,int y,int height) {
            var section=new Panel {BackColor=PanelTheme.Back,TabStop=false};Place(page,section,0,y,420,height);
            LabelAt(section,title,0,0,420,20,PanelTheme.BodySize,true);
            return section;
        }
        private void GeneralChoice(Panel section,string label,PanelChoices choice,int y) {
            LabelAt(section,label,0,y,112,32,PanelTheme.BodySize,false);
            choice.Flat=true;foreach(Control option in choice.Controls)option.BackColor=PanelTheme.Back;
            Place(section,choice,124,y,296,32);
            section.Resize+=delegate{choice.SetBounds(S(124),S(y),Math.Max(1,section.ClientSize.Width-S(124)),S(32));};
        }
        private void Drag(object sender,MouseEventArgs e){if(e.Button==MouseButtons.Left){Native.ReleaseCapture();Native.SendMessage(Handle,0xA1,new IntPtr(2),IntPtr.Zero);}}
        protected override void OnHandleCreated(EventArgs e){base.OnHandleCreated(e);WindowFrame.ConfigureNativeBorder(Handle);frame.UpdateShape(this,scale,smoothFrame!=null&&smoothFrame.Ready);}
        protected override void Dispose(bool disposing){if(disposing){tips.Dispose();if(actionsMenu!=null)actionsMenu.Dispose();if(smoothFrame!=null)smoothFrame.Dispose();}base.Dispose(disposing);}
    }
}
