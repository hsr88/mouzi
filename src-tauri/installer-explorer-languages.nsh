; Called after each MUI_LANGUAGE declaration, using its loaded NSIS language ID.
!macro MOUZI_EXPLORER_TEXT Language Title Subtitle Checkbox Description
  LangString MouziExplorerTitle ${LANG_${Language}} "${Title}"
  LangString MouziExplorerSubtitle ${LANG_${Language}} "${Subtitle}"
  LangString MouziExplorerInstallCheckbox ${LANG_${Language}} "${Checkbox}"
  LangString MouziExplorerDescription ${LANG_${Language}} "${Description}"
!macroend

!macro MOUZI_EXPLORER_LANGUAGE Language
  !if "${Language}" == "Arabic"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "مكونات Mouzi" \
      "اختر ما إذا كنت تريد دمج Mouzi مع مستكشف ملفات Windows." \
      "تثبيت قائمة السياق في مستكشف الملفات" \
      "طبّق قاعدة Mouzi مباشرة على الملفات المحددة في مستكشف الملفات. عند الحاجة، سيتم تنزيل Microsoft .NET 10 Desktop Runtime (x64) وتثبيته."
  !else if "${Language}" == "Bulgarian"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Компоненти на Mouzi" \
      "Изберете дали да интегрирате Mouzi с Windows Explorer." \
      "Инсталиране на контекстното меню на Explorer" \
      "Прилагайте правило на Mouzi директно към избраните файлове в Explorer. При необходимост Microsoft .NET 10 Desktop Runtime (x64) ще бъде изтеглен и инсталиран."
  !else if "${Language}" == "Dutch"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi-onderdelen" \
      "Kies of je Mouzi wilt integreren met Windows Verkenner." \
      "Contextmenu van Verkenner installeren" \
      "Pas een Mouzi-regel rechtstreeks toe op geselecteerde bestanden in Verkenner. Indien nodig wordt Microsoft .NET 10 Desktop Runtime (x64) gedownload en geïnstalleerd."
  !else if "${Language}" == "French"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Composants de Mouzi" \
      "Choisissez si vous souhaitez intégrer Mouzi à l’Explorateur Windows." \
      "Installer le menu contextuel de l’Explorateur" \
      "Appliquez une règle Mouzi directement aux fichiers sélectionnés dans l’Explorateur. Si nécessaire, Microsoft .NET 10 Desktop Runtime (x64) sera téléchargé et installé."
  !else if "${Language}" == "German"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi-Komponenten" \
      "Wählen Sie, ob Mouzi in den Windows-Explorer integriert werden soll." \
      "Explorer-Kontextmenü installieren" \
      "Wenden Sie eine Mouzi-Regel direkt auf ausgewählte Dateien im Explorer an. Bei Bedarf wird die Microsoft .NET 10 Desktop Runtime (x64) heruntergeladen und installiert."
  !else if "${Language}" == "Hebrew"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "רכיבי Mouzi" \
      "בחר אם לשלב את Mouzi בסייר הקבצים של Windows." \
      "התקנת תפריט ההקשר של סייר הקבצים" \
      "החל כלל של Mouzi ישירות על הקבצים שנבחרו בסייר הקבצים. במקרה הצורך, Microsoft .NET 10 Desktop Runtime (x64) יורד ויותקן."
  !else if "${Language}" == "Italian"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Componenti di Mouzi" \
      "Scegli se integrare Mouzi in Esplora file di Windows." \
      "Installa il menu contestuale di Esplora file" \
      "Applica una regola di Mouzi direttamente ai file selezionati in Esplora file. Se necessario, verrà scaricato e installato Microsoft .NET 10 Desktop Runtime (x64)."
  !else if "${Language}" == "Japanese"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi コンポーネント" \
      "Mouzi を Windows エクスプローラーに統合するかどうかを選択してください。" \
      "エクスプローラーのコンテキストメニューをインストールする" \
      "エクスプローラーで選択したファイルに Mouzi のルールを直接適用します。必要に応じて Microsoft .NET 10 Desktop Runtime (x64) がダウンロードされ、インストールされます。"
  !else if "${Language}" == "Korean"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi 구성 요소" \
      "Mouzi를 Windows 파일 탐색기에 통합할지 선택하세요." \
      "파일 탐색기 상황에 맞는 메뉴 설치" \
      "파일 탐색기에서 선택한 파일에 Mouzi 규칙을 직접 적용합니다. 필요한 경우 Microsoft .NET 10 Desktop Runtime (x64)을 다운로드하여 설치합니다."
  !else if "${Language}" == "Norwegian"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi-komponenter" \
      "Velg om du vil integrere Mouzi med Windows Filutforsker." \
      "Installer Filutforskerens kontekstmeny" \
      "Bruk en Mouzi-regel direkte på valgte filer i Filutforsker. Microsoft .NET 10 Desktop Runtime (x64) lastes ned og installeres ved behov."
  !else if "${Language}" == "Persian"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "اجزای Mouzi" \
      "انتخاب کنید که آیا Mouzi با کاوشگر فایل Windows یکپارچه شود." \
      "نصب منوی زمینهٔ کاوشگر فایل" \
      "یک قانون Mouzi را مستقیماً روی فایل‌های انتخاب‌شده در کاوشگر فایل اعمال کنید. در صورت نیاز، Microsoft .NET 10 Desktop Runtime (x64) دانلود و نصب خواهد شد."
  !else if "${Language}" == "Farsi"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "اجزای Mouzi" \
      "انتخاب کنید که آیا Mouzi با کاوشگر فایل Windows یکپارچه شود." \
      "نصب منوی زمینهٔ کاوشگر فایل" \
      "یک قانون Mouzi را مستقیماً روی فایل‌های انتخاب‌شده در کاوشگر فایل اعمال کنید. در صورت نیاز، Microsoft .NET 10 Desktop Runtime (x64) دانلود و نصب خواهد شد."
  !else if "${Language}" == "Polish"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Składniki Mouzi" \
      "Wybierz, czy zintegrować Mouzi z Eksploratorem plików Windows." \
      "Zainstaluj menu kontekstowe Eksploratora" \
      "Zastosuj regułę Mouzi bezpośrednio do wybranych plików w Eksploratorze. W razie potrzeby Microsoft .NET 10 Desktop Runtime (x64) zostanie pobrany i zainstalowany."
  !else if "${Language}" == "Portuguese"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Componentes do Mouzi" \
      "Escolha se pretende integrar o Mouzi com o Explorador de Ficheiros do Windows." \
      "Instalar o menu de contexto do Explorador" \
      "Aplique uma regra do Mouzi diretamente aos ficheiros selecionados no Explorador. Se necessário, o Microsoft .NET 10 Desktop Runtime (x64) será transferido e instalado."
  !else if "${Language}" == "PortugueseBR"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Componentes do Mouzi" \
      "Escolha se deseja integrar o Mouzi ao Explorador de Arquivos do Windows." \
      "Instalar o menu de contexto do Explorador" \
      "Aplique uma regra do Mouzi diretamente aos arquivos selecionados no Explorador. Se necessário, o Microsoft .NET 10 Desktop Runtime (x64) será baixado e instalado."
  !else if "${Language}" == "Russian"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Компоненты Mouzi" \
      "Выберите, нужно ли интегрировать Mouzi с Проводником Windows." \
      "Установить контекстное меню Проводника" \
      "Применяйте правило Mouzi непосредственно к выбранным файлам в Проводнике. При необходимости Microsoft .NET 10 Desktop Runtime (x64) будет загружен и установлен."
  !else if "${Language}" == "SimpChinese"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi 组件" \
      "选择是否将 Mouzi 集成到 Windows 文件资源管理器。" \
      "安装文件资源管理器右键菜单" \
      "直接对文件资源管理器中选中的文件应用 Mouzi 规则。如有需要，将下载并安装 Microsoft .NET 10 Desktop Runtime (x64)。"
  !else if "${Language}" == "Spanish"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Componentes de Mouzi" \
      "Elige si deseas integrar Mouzi con el Explorador de archivos de Windows." \
      "Instalar el menú contextual del Explorador" \
      "Aplica una regla de Mouzi directamente a los archivos seleccionados en el Explorador. Si es necesario, se descargará e instalará Microsoft .NET 10 Desktop Runtime (x64)."
  !else if "${Language}" == "SpanishInternational"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Componentes de Mouzi" \
      "Elige si deseas integrar Mouzi con el Explorador de archivos de Windows." \
      "Instalar el menú contextual del Explorador" \
      "Aplica una regla de Mouzi directamente a los archivos seleccionados en el Explorador. Si es necesario, se descargará e instalará Microsoft .NET 10 Desktop Runtime (x64)."
  !else if "${Language}" == "Swedish"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi-komponenter" \
      "Välj om du vill integrera Mouzi med Windows Utforskaren." \
      "Installera Utforskarens snabbmeny" \
      "Tillämpa en Mouzi-regel direkt på valda filer i Utforskaren. Microsoft .NET 10 Desktop Runtime (x64) hämtas och installeras vid behov."
  !else if "${Language}" == "TradChinese"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi 元件" \
      "選擇是否將 Mouzi 整合至 Windows 檔案總管。" \
      "安裝檔案總管右鍵選單" \
      "直接對檔案總管中選取的檔案套用 Mouzi 規則。如有需要，將下載並安裝 Microsoft .NET 10 Desktop Runtime (x64)。"
  !else if "${Language}" == "Turkish"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi bileşenleri" \
      "Mouzi'yi Windows Dosya Gezgini ile tümleştirmek isteyip istemediğinizi seçin." \
      "Dosya Gezgini bağlam menüsünü yükle" \
      "Gezgin'de seçilen dosyalara doğrudan bir Mouzi kuralı uygulayın. Gerektiğinde Microsoft .NET 10 Desktop Runtime (x64) indirilip yüklenir."
  !else if "${Language}" == "Ukrainian"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Компоненти Mouzi" \
      "Виберіть, чи інтегрувати Mouzi з Провідником Windows." \
      "Встановити контекстне меню Провідника" \
      "Застосовуйте правило Mouzi безпосередньо до вибраних файлів у Провіднику. За потреби Microsoft .NET 10 Desktop Runtime (x64) буде завантажено та встановлено."
  !else if "${Language}" == "Vietnamese"
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Thành phần Mouzi" \
      "Chọn có tích hợp Mouzi với File Explorer của Windows hay không." \
      "Cài đặt menu ngữ cảnh của File Explorer" \
      "Áp dụng quy tắc Mouzi trực tiếp cho các tệp được chọn trong File Explorer. Khi cần, Microsoft .NET 10 Desktop Runtime (x64) sẽ được tải xuống và cài đặt."
  !else
    !insertmacro MOUZI_EXPLORER_TEXT "${Language}" \
      "Mouzi components" \
      "Choose whether to integrate Mouzi with Windows Explorer." \
      "Install the Explorer context menu" \
      "Apply a Mouzi rule directly to selected files in Explorer. If required, Microsoft .NET 10 Desktop Runtime (x64) will be downloaded and installed."
  !endif
!macroend
