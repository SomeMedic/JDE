"use strict";

/* Kepler's offline editor. Rust owns connections, SQL generation and transactions. */
(function () {
  'use strict';

  const M = window.StrataModel,
    host = acquireVsCodeApi(),
    root = document.querySelector('#strata'),
    modal = document.querySelector('#modal');
  const S = {
    locale: 'en',
    connections: [],
    drafts: {},
    history: [],
    connection: null,
    connected: false,
    failedConnectionId: null,
    schema: [],
    table: null,
    structure: null,
    result: null,
    queryResult: null,
    relations: null,
    plan: null,
    transaction: {
      state: 'idle'
    },
    view: 'query',
    resultView: 'results',
    structureView: 'columns',
    planView: 'map',
    selectedRow: -1,
    focusColumn: 0,
    updates: new Map(),
    inserts: [],
    deletes: new Set(),
    offset: 0,
    pageSize: 100,
    filter: '',
    messages: [],
    busy: false,
    operation: '',
    navCollapsed: matchMedia('(max-width:650px)').matches,
    navigatorMode: false,
    zoom: 1,
    selectedRelation: null,
    selectedPlan: null
  };
  const pending = new Map();
  let sequence = 0,
    linksReady = false,
    persistTimer,
    noticeTimer,
    wizard = null,
    gridObserver = null,
    sql = '',
    priorFocus;
  const words = {
    linkMission: ['Link a Connection to Mission', 'Связать подключение с задачей Mission'],
    missingLink: ['This connection is no longer saved in Kepler.', 'Это подключение больше не сохранено в Kepler.'],
    finishFirst: ['Close this dialog and open the link again.', 'Закройте это окно и откройте ссылку ещё раз.'],
    files: ['Files', 'Файлы'],
    databases: ['Databases', 'Базы данных'],
    connections: ['Connections', 'Подключения'],
    noSaved: ['No saved connections', 'Нет подключений'],
    fileAccessShort: ['File Access', 'Доступ к файлам'],
    newConnection: ['New Connection', 'Новое подключение'],
    connections: ['Connections', 'Подключения'],
    query: ['Query', 'Запрос'],
    data: ['Data', 'Данные'],
    structure: ['Structure', 'Структура'],
    relations: ['Relations', 'Связи'],
    monitoring: ['Monitoring', 'Мониторинг'],
    history: ['History', 'История'],
    run: ['Run', 'Выполнить'],
    cancel: ['Cancel', 'Отмена'],
    stop: ['Stop', 'Остановить'],
    explain: ['Explain', 'План'],
    analyze: ['Analyze', 'Анализ'],
    results: ['Results', 'Результаты'],
    messages: ['Messages', 'Сообщения'],
    plan: ['Plan', 'План'],
    export: ['Export', 'Экспорт'],
    connect: ['Connect', 'Подключиться'],
    disconnect: ['Disconnect', 'Отключиться'],
    readOnly: ['Read Only', 'Только чтение'],
    readWrite: ['Read and Write', 'Чтение и запись'],
    noConnection: ['Connect to Your Database', 'Подключитесь к базе данных'],
    emptyHint: ['Create a connection to explore tables, write SQL and inspect your data.', 'Создайте подключение, чтобы изучать таблицы, писать SQL и работать с данными.'],
    selectConnection: ['Choose a Connection', 'Выберите подключение'],
    savedConnections: ['Saved Connections', 'Сохранённые подключения'],
    savedHint: ['Choose a saved connection to browse tables and run SQL.', 'Выберите подключение из списка, чтобы открыть таблицы и выполнять запросы.'],
    disconnected: ['Disconnected', 'Соединение закрыто'],
    reconnect: ['Reconnect', 'Подключиться снова'],
    requiredField: ['Fill in this field.', 'Заполните это поле.'],
    byteLimit: ['UTF-8 bytes. Shorten this value.', 'байт UTF-8. Сократите значение.'],
    selectTable: ['Select a Table', 'Выберите таблицу'],
    noRows: ['No Rows', 'Нет строк'],
    noRowsHint: ['The query completed without any result rows.', 'Запрос выполнен без строк результата.'],
    noResults: ['Ready for Your Query', 'Всё готово для запроса'],
    queryHint: ['Write SQL above and press ⌘↵ to execute it.', 'Напишите SQL выше и нажмите ⌘↵ для выполнения.'],
    add: ['Add', 'Добавить'],
    remove: ['Remove', 'Удалить'],
    edit: ['Edit', 'Изменить'],
    refresh: ['Refresh', 'Обновить'],
    save: ['Save', 'Сохранить'],
    close: ['Close', 'Закрыть'],
    back: ['Back', 'Назад'],
    next: ['Next', 'Далее'],
    name: ['Name', 'Название'],
    environment: ['Environment', 'Окружение'],
    host: ['Host', 'Адрес'],
    port: ['Port', 'Порт'],
    database: ['Database', 'База данных'],
    username: ['Username', 'Пользователь'],
    password: ['Password', 'Пароль'],
    savePassword: ['Store Password in macOS Keychain', 'Сохранить пароль в Связке ключей macOS'],
    access: ['Access Mode', 'Режим доступа'],
    advanced: ['Advanced Parameters', 'Расширенные параметры'],
    timeout: ['Query Timeout, Seconds', 'Ожидание запроса, секунд'],
    engine: ['Database Engine', 'СУБД'],
    connection: ['Connection', 'Подключение'],
    security: ['SSH / TLS', 'SSH / TLS'],
    test: ['Test Connection', 'Проверить подключение'],
    testing: ['Testing Connection…', 'Проверяем подключение…'],
    check: ['Test', 'Проверка'],
    saveOnly: ['Save Only', 'Только сохранить'],
    saveConnect: ['Save and Connect', 'Сохранить и подключиться'],
    tested: ['Connection Verified', 'Подключение проверено'],
    testHint: ['This test opened a separate connection and did not execute your editor SQL.', 'Проверка использовала отдельное соединение и не выполняла SQL из редактора.'],
    testFailed: ['Could Not Connect', 'Не удалось подключиться'],
    retry: ['Retry', 'Повторить'],
    chooseFile: ['Choose File', 'Выбрать файл'],
    sqliteFile: ['SQLite Database File', 'Файл базы данных SQLite'],
    fileAccess: ['Local files require an explicit macOS file grant.', 'Для локальных файлов нужно явное разрешение macOS.'],
    manageFiles: ['Local File Access', 'Доступ к локальным файлам'],
    noFileGrants: ['No Local File Permissions', 'Нет разрешений на локальные файлы'],
    revokeAccess: ['Revoke Access', 'Отозвать доступ'],
    unavailableFile: ['File Is Currently Unavailable', 'Файл сейчас недоступен'],
    sqliteReadAccess: ['SQLite · Read Only', 'SQLite · Только чтение'],
    sqliteWriteAccess: ['SQLite · Read and Write', 'SQLite · Чтение и запись'],
    localReadAccess: ['Read File', 'Чтение файла'],
    revokeFileHint: ['Disconnect and reopen Kepler to revoke this exact file permission? Saved connections will remain, but using this path will require permission again.', 'Отключиться и открыть Kepler заново для отзыва именно этого разрешения? Сохранённые подключения останутся, но для этого пути понадобится новое разрешение.'],
    restartNeeded: ['File Access Approved — Reopen Kepler', 'Доступ к файлу разрешён — откройте Kepler заново'],
    restartHint: ['Save the connection and restart this module to apply the selected-file permission.', 'Сохраните подключение и перезапустите модуль для применения разрешения.'],
    reopen: ['Save and Reopen Kepler', 'Сохранить и открыть Kepler заново'],
    sshEnabled: ['Connect Through SSH', 'Подключаться через SSH'],
    sshHost: ['SSH Host', 'Сервер SSH'],
    sshUsername: ['SSH Username', 'Пользователь SSH'],
    hostKey: ['Server Key SHA256 Fingerprint', 'SHA256-отпечаток ключа сервера'],
    pinHint: ['Verify the fingerprint through a trusted channel. Kepler never accepts an unknown server key automatically.', 'Проверьте отпечаток по доверенному каналу. Kepler не принимает неизвестный ключ автоматически.'],
    privateKey: ['Private Key PEM', 'Приватный ключ PEM'],
    clientCert: ['Client Certificate PEM', 'Клиентский сертификат PEM'],
    caCert: ['Root CA Certificate PEM', 'Корневой сертификат PEM'],
    tlsMode: ['TLS Verification', 'Проверка TLS'],
    verifyFull: ['Verify Certificate and Hostname', 'Проверять сертификат и имя сервера'],
    tlsOff: ['Disabled — Explicitly Unencrypted', 'Выключена — без шифрования'],
    tlsWarning: ['Use unencrypted connections only for a trusted local service.', 'Соединение без шифрования используйте только для доверенного локального сервиса.'],
    authHint: ['Secrets remain in memory unless you explicitly save them to Keychain.', 'Секреты остаются в памяти, пока вы явно не сохраните их в Связке ключей.'],
    oracleHint: ['Oracle requires a separately installed Oracle Instant Client.', 'Для Oracle нужен отдельно установленный Oracle Instant Client.'],
    restrictedRoleHint: ['For SQL Server and Oracle, also use a database account with minimal privileges; the client access mode does not replace server permissions.', 'Для SQL Server и Oracle используйте также учётную запись БД с минимальными правами: режим клиента не заменяет серверные разрешения.'],
    sqlserverTlsHint: ['SQL Server supports server TLS verification here, not client PEM certificate authentication.', 'Здесь поддерживается проверка TLS сервера SQL Server; аутентификация клиентским PEM-сертификатом не поддерживается.'],
    oracleTlsHint: ['Oracle mutual TLS is configured through an external wallet and Oracle Instant Client.', 'Взаимный TLS Oracle настраивается через внешний wallet и Oracle Instant Client.'],
    select: ['Select', 'Выбрать'],
    table: ['Table', 'Таблица'],
    filter: ['Filter Rows', 'Фильтр строк'],
    filterHint: ['JSON conditions, e.g. {"status":"paid"}', 'Условия JSON, например {"status":"paid"}'],
    applyFilter: ['Apply Filter', 'Применить фильтр'],
    previous: ['Previous Page', 'Предыдущая страница'],
    following: ['Next Page', 'Следующая страница'],
    rows: ['rows', 'строк'],
    limited: ['Result Limited', 'Результат ограничен'],
    page: ['Page', 'Страница'],
    addRow: ['Add Row', 'Добавить строку'],
    deleteRow: ['Delete Selected Row', 'Удалить выбранную строку'],
    review: ['Review Changes', 'Проверить изменения'],
    discardDrafts: ['Discard Drafts', 'Отменить черновики'],
    localDrafts: ['Local Draft Changes', 'Локальные черновики изменений'],
    unchanged: ['No Changes', 'Без изменений'],
    reviewHint: ['Review the SQL and bindings. Apply opens a transaction; it does not commit it.', 'Проверьте SQL и параметры. Применение откроет транзакцию, но не зафиксирует её.'],
    apply: ['Apply in Transaction', 'Применить в транзакции'],
    commit: ['Commit', 'Зафиксировать'],
    rollback: ['Roll Back', 'Откатить'],
    begin: ['Begin Transaction', 'Начать транзакцию'],
    openTransaction: ['Transaction Open', 'Транзакция открыта'],
    transactionHint: ['Changes are visible in this session until COMMIT.', 'Изменения видны в этом сеансе до COMMIT.'],
    committed: ['Changes Committed', 'Изменения зафиксированы'],
    rolledBack: ['Transaction Rolled Back', 'Транзакция отменена'],
    commitHint: ['Commit all uncommitted changes in this connection?', 'Зафиксировать все выполненные изменения этого соединения?'],
    rollbackHint: ['Roll back all uncommitted changes in this connection? This does not affect other sessions.', 'Откатить все выполненные изменения этого соединения? Другие сеансы не затрагиваются.'],
    unsavedHint: ['Local data drafts will be discarded. Continue?', 'Локальные черновики данных будут потеряны. Продолжить?'],
    disconnectHint: ['Disconnecting closes this session. Roll back the open transaction first.', 'Отключение закроет сеанс. Сначала откатите открытую транзакцию.'],
    field: ['Field', 'Поле'],
    type: ['Type', 'Тип'],
    nullable: ['Nullable', 'Допускает NULL'],
    default: ['Default', 'По умолчанию'],
    key: ['Key', 'Ключ'],
    columns: ['Fields', 'Поля'],
    indexes: ['Indexes', 'Индексы'],
    constraints: ['Constraints', 'Ограничения'],
    triggers: ['Triggers', 'Триггеры'],
    none: ['None', 'Нет'],
    yes: ['Yes', 'Да'],
    no: ['No', 'Нет'],
    noItems: ['Nothing Here Yet', 'Пока ничего нет'],
    details: ['Details', 'Подробности'],
    foreignKey: ['Foreign Key', 'Внешний ключ'],
    onDelete: ['On Delete', 'При удалении'],
    onUpdate: ['On Update', 'При обновлении'],
    fit: ['Fit', 'Уместить'],
    findTable: ['Find a Table', 'Найти таблицу'],
    map: ['Map', 'Карта'],
    tree: ['Tree', 'Дерево'],
    estimated: ['Estimated Plan', 'Оценочный план'],
    actual: ['Actual Plan', 'Фактический план'],
    analyzeWarning: ['EXPLAIN ANALYZE Executes This SQL', 'EXPLAIN ANALYZE выполнит этот SQL'],
    analyzeHint: ['The database will execute the query, including any side effects. Review the SQL and connection before continuing.', 'База данных выполнит запрос, включая его побочные эффекты. Проверьте SQL и подключение перед продолжением.'],
    buffers: ['Include Buffers', 'Показать буферы'],
    executeAnalyze: ['Execute and Analyze', 'Выполнить и проанализировать'],
    estimatedHint: ['Cost is an optimizer estimate, not milliseconds.', 'Стоимость — оценка оптимизатора, а не миллисекунды.'],
    actualHint: ['Times and buffers include child nodes. Do not add them together.', 'Время и буферы включают дочерние узлы. Не суммируйте их.'],
    cost: ['Cost', 'Стоимость'],
    estimatedRows: ['Estimated Rows', 'Оценка строк'],
    actualRows: ['Actual Rows', 'Фактические строки'],
    time: ['Time', 'Время'],
    loops: ['Loops', 'Циклы'],
    useQuery: ['Use Query', 'Открыть запрос'],
    administration: ['Administration', 'Администрирование'],
    backup: ['Backups', 'Резервные копии'],
    sqlReview: ['SQL Review', 'Проверка SQL'],
    newTable: ['Create Table', 'Создать таблицу'],
    newSchema: ['Create Schema', 'Создать схему'],
    sqlHint: ['Administration uses SQL in the current connection and its permissions. Review and execute the statement explicitly.', 'Администрирование использует SQL и права текущего соединения. Проверьте и выполните выражение явно.'],
    editCell: ['Edit Cell', 'Изменить ячейку'],
    nullValue: ['Set NULL', 'Установить NULL'],
    value: ['Value', 'Значение'],
    insertHint: ['Leave a generated field empty to use its database default.', 'Оставьте автоматически создаваемое поле пустым для значения по умолчанию.'],
    busy: ['An Operation Is Already Running', 'Операция уже выполняется'],
    canceled: ['Operation Canceled', 'Операция отменена'],
    error: ['Operation Failed', 'Не удалось выполнить операцию'],
    copied: ['Copied', 'Скопировано'],
    saved: ['Saved', 'Сохранено'],
    readOnlyHint: ['Reconnect in read-and-write mode to edit data.', 'Для редактирования подключитесь в режиме чтения и записи.'],
    noPrimaryKey: ['This table has no primary key. Use SQL to make reviewed changes.', 'У таблицы нет первичного ключа. Для контролируемых изменений используйте SQL.'],
    queryResult: ['Query Result', 'Результат запроса'],
    restart: ['Restart Module', 'Перезапустить модуль'],
    invalidJson: ['Enter Valid JSON', 'Введите корректный JSON'],
    invalid_integer: ['Enter a Whole Number', 'Введите целое число'],
    invalid_boolean: ['Enter true or false', 'Введите true или false'],
    invalid_request: ['Invalid Request', 'Некорректный запрос'],
    permission_denied: ['Permission Denied', 'Недостаточно разрешений'],
    not_connected: ['Connect to a Database First', 'Сначала подключитесь к базе данных'],
    conflict: ['Data Changed Outside This Session', 'Данные изменились вне этого сеанса'],
    transaction_unknown: ['Connection Lost — Transaction Outcome Is Unknown', 'Связь потеряна — результат транзакции неизвестен'],
    timeout: ['Query Timed Out', 'Истекло время выполнения запроса'],
    cancelled: ['Operation Canceled', 'Операция отменена'],
    unsupported_operation: ['This Operation Is Not Available for This Engine', 'Операция недоступна для этой СУБД'],
    parameters: ['Bound Parameters', 'Параметры запроса'],
    runSelection: ['Run Selection', 'Выполнить выделение'],
    showNavigator: ['Show Databases', 'Показать базы данных'],
    savedConnections: ['Saved Connections', 'Сохранённые подключения'],
    deleteConnectionHint: ['Remove this saved connection? The database and its files will be kept.', 'Удалить сохранённое подключение? База данных и её файлы сохранятся.'],
    choose: ['Choose', 'Выбрать'],
    unknown: ['Unknown', 'Неизвестно'],
    working: ['Working…', 'Выполняется…']
  };
  const t = key => (words[key] || [key, key])[S.locale === 'ru' ? 1 : 0];
  Object.assign(words, {
    queryTimeout: ['Query Timeout, Seconds', 'Ожидание запроса, секунд'],
    oraclePath: ['Oracle Instant Client Directory', 'Каталог Oracle Instant Client'],
    filterHint: ['Equality filter: {"column":"status","value":"paid"}', 'Фильтр равенства: {"column":"status","value":"paid"}'],
    implicitCommit: ['This engine commits DDL implicitly. Applying cannot be rolled back.', 'Эта СУБД автоматически фиксирует DDL. Применённые изменения нельзя будет откатить.'],
    applyDdl: ['Apply Reviewed SQL', 'Применить проверенный SQL'],
    unknownReconnectHint: ['The previous transaction outcome is unknown. Check the database before retrying writes. Reconnect?', 'Результат предыдущей транзакции неизвестен. Проверьте базу перед повтором записи. Подключиться заново?'],
    cancellationRequested: ['Cancellation Requested', 'Запрошена отмена'],
    read_only_connection: ['This Connection Is Read Only', 'Это подключение доступно только для чтения'],
    session_busy: ['An Operation Is Already Running', 'Операция уже выполняется'],
    transaction_requires_rollback: ['Roll Back the Failed Transaction First', 'Сначала откатите неудачную транзакцию'],
    invalid_connection: ['Check the Connection Parameters', 'Проверьте параметры подключения'],
    invalid_filter: ['Use a Column and Value Equality Filter', 'Укажите столбец и значение фильтра равенства'],
    connection_closed: ['Connection Closed', 'Соединение закрыто'],
    transaction_open: ['Finish the Open Transaction First', 'Сначала завершите открытую транзакцию'],
    generatedSql: ['Review SQL Before Applying', 'Проверьте SQL перед применением'],
    grantHint: ['Use a role with the privileges required by this operation.', 'Используйте роль с правами, необходимыми для этой операции.'],
    invalid_base64: ['Enter Valid Base64 Data, Up to 64 KiB', 'Введите корректные данные base64 размером до 64 КиБ'],
    clearFilter: ['Clear Filter', 'Сбросить фильтр'],
    filterColumn: ['Column', 'Столбец'],
    filterValue: ['Equals', 'Равно'],
    credentialsSaved: ['Credentials Are Stored in Keychain', 'Учётные данные сохранены в Связке ключей'],
    forgetCredentials: ['Forget Saved Credentials', 'Удалить сохранённые учётные данные'],
    forgetCredentialsHint: ['Remove this connection’s saved password and private keys from Keychain?', 'Удалить пароль и закрытые ключи этого подключения из Связки ключей?'],
    query_cancelled: ['Query Canceled; Reconnect Before Continuing', 'Запрос отменён; подключитесь заново для продолжения'],
    query_timeout: ['Query Timed Out; Reconnect Before Continuing', 'Истекло время запроса; подключитесь заново для продолжения'],
    connection_lost: ['Database Connection Lost', 'Соединение с базой потеряно'],
    connection_requires_reconnect: ['Reconnect to Continue', 'Для продолжения подключитесь заново'],
    finish_open_transaction_first: ['Commit or Roll Back the Open Transaction First', 'Сначала зафиксируйте или откатите открытую транзакцию'],
    no_open_transaction: ['No Transaction Is Open', 'Нет открытой транзакции'],
    use_transaction_controls: ['Use the Explicit Commit and Rollback Controls', 'Используйте кнопки фиксации и отката транзакции'],
    ddl_implicit_commit_requires_separate_review: ['Review DDL in Administration Before Applying', 'Перед применением проверьте DDL в разделе администрирования'],
    review_expired: ['This Review Has Expired; Review the Changes Again', 'Проверка устарела; проверьте изменения заново'],
    row_conflict_batch_rolled_back: ['A Row Changed Externally; the Entire Batch Was Rolled Back', 'Строка изменена извне; весь пакет изменений отменён'],
    transaction_outcome_unknown: ['Connection Lost — Check the Transaction Outcome in the Database', 'Связь потеряна — проверьте результат транзакции в базе'],
    non_transactional_table_read_only: ['This Table Cannot Roll Back Writes and Is Read Only in Kepler', 'Эта таблица не поддерживает откат записей и доступна в Kepler только для чтения'],
    transaction_safety_unknown: ['Transaction Safety Could Not Be Verified for This Statement or Table', 'Не удалось подтвердить безопасность транзакции для этого выражения или таблицы'],
    explicit_transaction_required: ['Start a Transaction Before Writing', 'Перед записью начните транзакцию'],
    mysql_implicit_commit_requires_administrative_workflow: ['Review Statements with Implicit Commits in Administration', 'Выражения с неявной фиксацией проверяйте в разделе администрирования'],
    rollback_incomplete_non_transactional: ['Rollback Was Incomplete; Check the Database Before Continuing', 'Откат выполнен не полностью; проверьте базу перед продолжением'],
    transaction_completion_warning: ['The Server Reported a Transaction Warning; Check Its Outcome', 'Сервер сообщил о предупреждении транзакции; проверьте её результат'],
    invalid_sql: ['Enter One Valid SQL Statement', 'Введите одно корректное выражение SQL'],
    administration_statement_required: ['Use CREATE, ALTER, DROP, TRUNCATE, COMMENT, GRANT or REVOKE Here', 'Здесь допустимы CREATE, ALTER, DROP, TRUNCATE, COMMENT, GRANT или REVOKE'],
    one_statement_required: ['Review One SQL Statement at a Time', 'Проверяйте по одному выражению SQL'],
    result_limit_exceeded: ['Result Exceeds the Safe Limit; Select Fewer Rows or Columns', 'Результат превышает безопасный предел; выберите меньше строк или столбцов'],
    storage_limit_exceeded: ['Draft Storage Is Full; Export SQL Before Closing This Module', 'Хранилище черновиков заполнено; сохраните SQL вне модуля перед закрытием'],
    draft_limit_exceeded: ['SQL Draft Exceeds the Storage Limit', 'Черновик SQL превышает предел хранилища'],
    connection_limit_exceeded: ['A Workspace Supports Up to 32 Saved Connections', 'В рабочей области можно сохранить до 32 подключений'],
    unknown_column: ['The Filter Column No Longer Exists; Refresh the Table', 'Столбец фильтра больше не существует; обновите таблицу'],
    use_sql_editor_for_expression_filter: ['Use the SQL Editor for Expression Filters', 'Для фильтров с выражениями используйте редактор SQL'],
    sqlite_analyze_plan_unavailable: ['SQLite Provides an Estimated Query Plan; Actual ANALYZE Is Unavailable', 'SQLite предоставляет оценочный план; фактический ANALYZE недоступен'],
    statement_cannot_be_explained: ['This Statement Cannot Be Explained', 'Для этого выражения нельзя получить план'],
    plan_adapter_unavailable: ['Execution Plans Are Unavailable for This Engine', 'Планы выполнения недоступны для этой СУБД'],
    sqlserver_plan_permission_required: ['SQL Server Requires SHOWPLAN Permission', 'SQL Server требует разрешение SHOWPLAN'],
    oracle_plan_table_write_permission_required: ['Oracle Requires Write Access to PLAN_TABLE and a Read-and-Write Connection', 'Oracle требует запись в PLAN_TABLE и подключение с правом записи'],
    oracle_cursor_statistics_permission_required: ['Oracle Cursor Statistics Require Additional Database Privileges', 'Для статистики курсора Oracle нужны дополнительные права'],
    truncated_cell_not_editable: ['This Value Is Truncated and Cannot Be Edited Safely', 'Это значение обрезано; его нельзя безопасно редактировать'],
    invalid_json_cell: ['Enter a Valid JSON Value', 'Введите корректное значение JSON'],
    binary_parameter_limit_exceeded: ['Binary Values Are Limited to 64 KiB', 'Двоичные значения ограничены 64 КиБ'],
    file_permission_required: ['Authorize This File Through the Native File Chooser', 'Разрешите доступ к файлу через системный диалог'],
    disconnect_before_restart: ['Disconnect Before Reopening Kepler', 'Отключитесь перед повторным открытием Kepler'],
    stored_credentials_unavailable: ['Keychain Is Unavailable; Connecting Without Saved Credentials', 'Связка ключей недоступна; подключение без сохранённых учётных данных'],
  });
  function el(tag, attrs = {}, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(attrs)) {
      if (value == null) continue;
      if (key === 'class') node.className = value;
      else if (key === 'text') node.textContent = value;
      else if (key.startsWith('on')) node.addEventListener(key.slice(2), value);
      else if (key === 'style') {
        for (const [property, setting] of Object.entries(value)) {
          if (property.startsWith('--')) node.style.setProperty(property, setting);
          else node.style[property] = setting;
        }
      } else if (key in node && !key.startsWith('aria')) node[key] = value;
      else if (value !== false) node.setAttribute(key, value === true ? '' : value);
    }
    for (const child of children.flat(Infinity)) if (child != null && child !== false) node.append(child instanceof Node ? child : document.createTextNode(String(child)));
    return node;
  }
  const paths = {
    add: 'M8 2v12M2 8h12',
    close: 'm3 3 10 10M13 3 3 13',
    play: 'm5 3 8 5-8 5Z',
    stop: 'M4 4h8v8H4Z',
    chevron: 'm6 3 5 5-5 5',
    down: 'm3 6 5 5 5-5',
    table: 'M2 3h12v10H2ZM2 6h12M6 6v7M10 6v7',
    database: 'M14 4c0 3-12 3-12 0s12-3 12 0ZM2 4v8c0 3 12 3 12 0V4M2 8c0 3 12 3 12 0',
    file: 'M4 1h6l3 3v11H3V1Zm6 0v4h3M5 8h6M5 11h6',
    folder: 'M1 4h5l2 2h7v8H1Z',
    search: 'M11 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0Zm-1 3 4 4',
    refresh: 'M13 5a5 5 0 1 0 0 6M13 1v4H9',
    lock: 'M4 7V5a4 4 0 0 1 8 0v2M3 7h10v7H3Z',
    edit: 'm3 10 7-7 3 3-7 7-4 1Zm6-6 3 3',
    check: 'm3 8 3 3 7-7',
    upload: 'M8 12V2m-4 4 4-4 4 4M2 11v4h12v-4',
    download: 'M8 2v10m-4-4 4 4 4-4M2 12v3h12v-3',
    trash: 'M2 4h12M6 1h4l1 3M4 4l1 11h6l1-11M7 7v5M9 7v5',
    history: 'M3 3v4h4M3 7a5 5 0 1 1 0 4M8 4v4l3 2',
    key: 'M8 7a3 3 0 1 0 0-1M8 7l6 6m-2-2 2-2',
    link: 'm6 10-1 1a3 3 0 0 1-4-4l4-4a3 3 0 0 1 4 0M10 6l1-1a3 3 0 0 1 4 4l-4 4a3 3 0 0 1-4 0M5 11l6-6',
    gear: 'M8 5a3 3 0 1 0 0 6 3 3 0 0 0 0-6ZM8 1v2m0 10v2M1 8h2m10 0h2M3 3l2 2m6 6 2 2M3 13l2-2m6-6 2-2',
    eye: 'M1 8s3-5 7-5 7 5 7 5-3 5-7 5-7-5-7-5Zm10 0a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
    fit: 'M1 6V1h5m4 0h5v5M1 10v5h5m4 0h5v-5',
    minus: 'M3 8h10',
    warning: 'm8 1 7 13H1ZM8 5v4m0 3v.1',
    terminal: 'm2 3 5 5-5 5m7 0h5',
    tree: 'M8 1v4M3 9V5h10v4M1 10h4v4H1Zm5 0h4v4H6Zm5 0h4v4h-4Z',
    arrow: 'M2 8h12m-5-5 5 5-5 5',
    menu: 'M2 4h12M2 8h12M2 12h12'
  };
  function icon(name) {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 16 16');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.5');
    svg.setAttribute('aria-hidden', 'true');
    const p = document.createElementNS(svg.namespaceURI, 'path');
    p.setAttribute('d', paths[name] || paths.file);
    svg.append(p);
    return svg;
  }
  function logo() {
    const n = document.querySelector('#strata-logo').content.cloneNode(true);
    const svg = n.querySelector('svg');
    if (svg) svg.classList.add('strata-mark');
    return n;
  }
  function engineLogo(engine) {
    const id = M.engine(engine).id;
    const image = document.querySelector('#engine-logos').content.querySelector(`[data-engine="${id}"]`);
    return el('span', { class: 'engine', 'aria-hidden': 'true' }, image.cloneNode());
  }
  function button(key, action, options = {}) {
    const {
      glyph,
      disabled,
      className = '',
      compact,
      label,
      ...rest
    } = options;
    return el('button', {
      type: 'button',
      class: className,
      disabled: !!disabled,
      title: label || t(key),
      'aria-label': label || t(key),
      onclick: action,
      ...rest
    }, glyph && icon(glyph), compact ? el('span', { class: 'tool-label' }, t(key)) : label ?? t(key));
  }
  function iconButton(key, action, glyph, disabled = false) {
    return button(key, action, {
      glyph,
      disabled,
      className: 'icon',
      label: ''
    });
  }
  function notify(message, error = false) {
    const n = document.querySelector('#notice');
    n.textContent = message;
    n.classList.toggle('error', error);
    n.hidden = false;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => n.hidden = true, error ? 6500 : 3000);
    document.querySelector('#announcement').textContent = message;
  }
  function errorText(error) {
    const code = typeof error === 'string' ? error : error?.code || 'error';
    if (words[code]) return t(code);
    const prefix=code.split(':',1)[0];
    if(prefix==='batch_rolled_back') return t('rolledBack')+': '+errorText(code.slice(prefix.length+1));
    if(words[prefix])return t(prefix);
    return t('error') + ': ' + code.slice(0, 800);
  }
  function request(operation, args = {}) {
    const id = 'strata-' + ++sequence;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        pending.delete(id);
        reject('timeout');
      }, 310000);
      pending.set(id, {
        resolve,
        reject,
        timeout
      });
      host.postMessage({
        action: 'strata',
        id,
        operation,
        args
      });
    });
  }
  async function run(operation, args = {}, options = {}) {
    if (S.busy && !options.parallel) throw 'busy';
    if (!options.parallel) {
      S.busy = true;
      S.operation = operation;
      renderOperation();
      updateButtons();
    }
    try {
      const result = await request(operation, args);
      observe(result);
      return result;
    } catch (error) {
      if (!options.silent) {
        notify(errorText(error), true);
        S.messages.unshift({
          error: true,
          text: errorText(error)
        });
      }
      throw error;
    } finally {
      if (!options.parallel) {
        S.busy = false;
        S.operation = '';
        renderOperation();
        renderNavigator();
        renderTransaction();
        updateButtons();
      }
    }
  }
  function observe(result) {
    if (result?.transaction) {
      S.transaction = typeof result.transaction === 'string' ? {
        state: result.transaction
      } : result.transaction;
      renderTransaction();
    }
    if (result?.history) S.history = M.array(result.history);
  }
  function activeTx() {
    return ['open', 'failed'].includes(S.transaction?.state);
  }
  function dirty() {
    return S.updates.size + S.inserts.length + S.deletes.size > 0;
  }
  function clearDrafts() {
    S.updates.clear();
    S.inserts = [];
    S.deletes.clear();
    S.selectedRow = -1;
  }
  function persist() {
    clearTimeout(persistTimer);
    persistTimer = setTimeout(() => {
      S.drafts[S.connection?.id || 'scratch'] = sql.slice(0, 131072);
      host.postMessage({
        action: 'persist',
        state: M.persistent({
          connections: S.connections,
          drafts: S.drafts
        })
      });
    }, 200);
  }
  function persistNow() {
    clearTimeout(persistTimer);
    S.drafts[S.connection?.id || 'scratch'] = sql.slice(0, 131072);
    const state = M.persistent({
      connections: S.connections,
      drafts: S.drafts
    });
    host.postMessage({
      action: 'persist',
      state
    });
    return state;
  }
  function clearResult() {
    S.result = null;
    S.queryResult = null;
    S.table = null;
    S.structure = null;
    clearDrafts();
    S.offset = 0;
  }
  function updateButtons() {
    for (const b of root.querySelectorAll('[data-needs-idle]')) b.disabled = S.busy;
    for (const b of root.querySelectorAll('[data-needs-connected]')) b.disabled = !S.connected || S.busy;
    const cancel = root.querySelector('[data-cancel]');
    if (cancel) cancel.disabled = !S.busy;
    updateDataActions();
    if (wizard) for (const b of modal.querySelectorAll('button:not(.icon)')) b.disabled = S.busy;
  }
  function currentConnection(id) {
    return S.connections.find(c => c.id === id);
  }
  async function connect(config) {
    if (S.transaction.state === 'unknown' && !(await confirmDialog(t('transaction_unknown'), t('unknownReconnectHint')))) return;
    if (activeTx()) {
      notify(t('disconnectHint'), true);
      return;
    }
    if (dirty() && !(await confirmDialog(t('discardDrafts'), t('unsavedHint')))) return;
    persistNow();
    let r;
    try {
      r = await run('connect', {config});
    } catch (error) {
      if (!S.connected && error !== 'busy') {
        S.failedConnectionId = config.id;
        render();
      }
      throw error;
    }
    S.failedConnectionId = null;
    S.connection = M.config(config);
    S.connected = true;
    S.transaction = r.transaction || {
      state: 'idle'
    };
    sql = S.drafts[config.id] || '';
    clearResult();
    S.schema = [];
    render();
    await loadSchema();
  }
  async function disconnect() {
    persistNow();
    if (activeTx()) {
      if (!(await confirmDialog(t('rollback'), t('disconnectHint')))) return;
      await run('rollback', {
        confirmed: true
      });
    }
    if (dirty() && !(await confirmDialog(t('discardDrafts'), t('unsavedHint')))) return;
    await run('disconnect', {
      confirmed: true
    });
    S.connected = false;
    S.schema = [];
    clearResult();
    render();
  }
  async function loadSchema() {
    const r = await run('schema');
    S.schema = M.array(r.tables);
    publishNavigator();
    renderNavigator();
    return r;
  }
  function publishNavigator() {
    host.postMessage({
      action: 'strata_navigator',
      connections: S.connections.map(c => ({
        id: c.id,
        name: c.name,
        engine: c.engine,
        connected: S.connected && S.connection?.id === c.id,
        tables: S.connection?.id === c.id ? S.schema : []
      }))
    });
  }
  function render() {
    root.replaceChildren(renderNavigator(), renderWorkbench());
    renderOperation();
    renderView();
    renderTransaction();
    updateButtons();
  }
  function renderNavigator() {
    const nav = el('aside', {
      class: 'navigator' + (S.navCollapsed ? ' collapsed' : ''),
      'aria-label': t('databases')
    });
    nav.append(el('div', {
      class: 'navigator-switch'
    }, button('files', () => {
      persistNow();
      host.postMessage({
        action: 'strata_show_files'
      });
    }, {
      glyph: 'folder'
    }), el('span', { class: 'active', 'aria-current': 'page' }, icon('database'), t('databases'))));
    const panel = el('div', { class: 'navigator-body' });
    panel.append(el('div', {
      class: 'navigator-heading line'
    }, el('h2', {}, t('connections')), iconButton('newConnection', () => openWizard(), 'add')));
    const tree = el('div', {
      class: 'tree'
    });
    for (const c of S.connections) {
      const active = S.connection?.id === c.id;
      const label = c.name || M.engine(c.engine).name;
      const row = el('button', {
        type: 'button',
        class: 'tree-row connection' + (active ? ' selected' : ''),
        title: label,
        'aria-label': label,
        disabled: S.busy,
        onclick: () => connect(c).catch(() => {})
      }, engineLogo(c.engine), el('span', { class: 'grow connection-name' }, label),
      el('span', { class: 'dot' + (active && S.connected ? ' online' : '') }));
      tree.append(el('div', { class: 'line' }, row,
        iconButton('edit', () => openWizard(c), 'gear', S.busy)));
      if (active && S.connected) {
        const groups = new Map();
        for (const table of S.schema) {
          const schema = table.schema || 'main';
          if (!groups.has(schema)) groups.set(schema, []);
          groups.get(schema).push(table);
        }
        for (const [schema, tables] of groups) {
          tree.append(el('div', {
            class: 'tree-row schema'
          }, icon('down'), icon('folder'), schema));
          for (const table of tables) tree.append(button(table.name, () => selectTable(table), {
            label: table.name,
            glyph: table.kind === 'view' ? 'eye' : 'table',
            className: 'tree-row table' + (S.table?.name === table.name && S.table?.schema === table.schema ? ' selected' : ''),
            disabled: S.busy
          }));
        }
      }
    }
    if (!S.connections.length) tree.append(el('p', { class: 'empty-tree' }, t('noSaved')));
    panel.append(tree, el('div', {
      class: 'navigator-bottom'
    }, button('administration', () => {
      S.view = 'monitoring';
      renderView();
    }, {
      glyph: 'gear',
      disabled: !S.connected
    }), button('history', () => {
      S.view = 'history';
      renderView();
    }, {
      glyph: 'history'
    }), button('fileAccessShort', () => openFileAccess().catch(error => notify(errorText(error), true)), {
      'aria-label': t('manageFiles'),
      title: t('manageFiles'),
      glyph: 'lock',
      disabled: S.busy
    })));
    nav.append(panel);
    const old = root.querySelector('.navigator');
    if (old) old.replaceWith(nav);
    return nav;
  }
  function renderWorkbench() {
    const work = el('section', {
      class: 'workbench'
    });
    const tabs = el('nav', {
      class: 'tabs',
      'aria-label': 'Kepler'
    }, button('showNavigator', () => {
      S.navCollapsed = !S.navCollapsed;
      renderNavigator();
    }, {
      glyph: 'menu',
      className: 'nav-toggle icon',
      style: {
        display: 'none'
      }
    }));
    for (const key of ['query', 'data', 'structure', 'relations', 'monitoring', 'history']) tabs.append(button(key, () => switchView(key), {
      className: 'tab' + (S.view === key ? ' active' : ''),
      'data-view': key
    }));
    if (window.jdeLinks && S.connections.length) {
      tabs.append(el('span', {class:'spacer'}), iconButton('linkMission', linkConnection, 'link'));
    }
    const toolbar = el('div', {
      class: 'context line',
      hidden: !S.connections.length
    });
    const selected = S.connected ? S.connection :
      M.connectionPrompt(S.connections, S.connection, S.failedConnectionId).connection;
    const select = el('select', {
      class: 'connection-select',
      'aria-label': t('selectConnection'),
      onchange: e => {
        const c = currentConnection(e.target.value);
        if (c) connect(c).catch(() => {});
      }
    });
    select.append(el('option', {
      value: ''
    }, t('selectConnection')));
    for (const c of S.connections) select.append(el('option', {
      value: c.id,
      selected: c.id === selected?.id
    }, c.name || M.engine(c.engine).name));
    toolbar.append(select, button('newConnection', () => openWizard(), {
      glyph: 'add',
      className: 'icon',
      label: ''
    }), el('span', {
      class: 'divider'
    }), button('run', () => executeQuery().catch(() => {}), {
      glyph: 'play',
      className: 'primary',
      'data-needs-connected': true
    }), button('stop', () => request('cancel').then(() => notify(t('canceled'))).catch(e => notify(errorText(e), true)), {
      compact: true,
      glyph: 'stop',
      'data-cancel': true
    }), button('explain', () => executePlan(false).catch(() => {}), {
      compact: true,
      glyph: 'tree',
      'data-needs-connected': true
    }), button('analyze', () => analyzeDialog(), {
      compact: true,
      glyph: 'terminal',
      'data-needs-connected': true
    }), el('span', {
      class: 'spacer'
    }), el('span', {
      class: 'badge' + (selected?.readOnly === false ? ' write' : ''),
      hidden: !selected
    }, icon(selected?.readOnly === false ? 'edit' : 'lock'), t(selected?.readOnly === false ? 'readWrite' : 'readOnly')), button(S.connected ? 'disconnect' : 'connect', () => S.connected ? disconnect().catch(() => {}) : selected ? connect(selected).catch(() => {}) : chooseConnection(), {
      glyph: S.connected ? 'close' : 'database',
      'data-needs-idle': true
    }));
    work.append(tabs, toolbar, el('div', {
      id: 'operation'
    }), el('div', {
      class: 'view-content',
      id: 'view'
    }), el('div', {
      id: 'transaction'
    }));
    return work;
  }
  function renderOperation() {
    const n = root.querySelector('#operation');
    if (!n) return;
    n.replaceChildren();
    if (S.busy) n.append(el('div', {
      class: 'operation'
    }, el('span', {
      class: 'spinner'
    }), t('working'), el('span', {
      class: 'mono small'
    }, S.operation)));
  }
  function renderTransaction() {
    const n = root.querySelector('#transaction');
    if (!n) return;
    n.replaceChildren();
    if (S.transaction.state === 'unknown') {
      n.append(el('div', {class:'transaction-bar error'}, icon('warning'), el('strong',{},t('transaction_unknown'))));
      return;
    }
    if (!activeTx()) return;
    n.append(el('div', {
      class: 'transaction-bar'
    }, icon('database'), el('div', {
      class: 'grow'
    }, el('strong', {}, t('openTransaction')), el('p', {}, t('transactionHint')), el('small', {
      class: 'mono'
    }, S.connection?.name + ' / ' + S.connection?.database)), button('rollback', () => transactionAction('rollback'), {
      className: 'danger secondary',
      disabled: S.busy
    }), button('commit', () => transactionAction('commit'), {
      className: 'primary',
      disabled: S.busy || S.transaction.state !== 'open'
    })));
  }
  async function transactionAction(operation) {
    const confirmed = await confirmDialog(t(operation), t(operation === 'commit' ? 'commitHint' : 'rollbackHint'), operation === 'rollback');
    if (!confirmed) return;
    try {
      await run(operation, {
        confirmed: true
      });
      clearDrafts();
      notify(t(operation === 'commit' ? 'committed' : 'rolledBack'));
      if (S.view === 'data' && S.table) await loadData();else renderView();
    } catch {}
  }
  async function switchView(view) {
    if (dirty() && !['data', 'structure'].includes(view) && !(await confirmDialog(t('discardDrafts'), t('unsavedHint')))) return;
    if (dirty() && !['data', 'structure'].includes(view)) clearDrafts();
    S.view = view;
    renderView();
    if (!S.connected) return;
    try {
      if (view === 'relations') {
        S.relations = await run('relations');
        renderView();
      } else if (view === 'monitoring') {
        S.monitoring = await run('monitoring');
        renderView();
      } else if (view === 'history') {
        const r = await run('history');
        S.history = M.array(r.history || r);
        renderView();
      } else if (view === 'structure' && S.table) {
        await loadStructure();
      } else if (view === 'data' && S.table) {
        await loadData();
      }
    } catch {}
  }
  function renderView() {
    const view = root.querySelector('#view');
    if (!view) return;
    for (const tab of root.querySelectorAll('[data-view]')) tab.classList.toggle('active', tab.dataset.view === S.view);
    for (const control of root.querySelectorAll('.context [data-needs-connected]')) control.hidden = S.view !== 'query';
    gridObserver?.disconnect();
    gridObserver = null;
    view.replaceChildren();
    if (!S.connected && S.view !== 'history') {
      const {kind, connection} = M.connectionPrompt(S.connections, S.connection, S.failedConnectionId);
      if (kind === 'new') {
        view.append(empty('noConnection', 'emptyHint', button('newConnection', () => openWizard(), {
          className:'primary', glyph:'add'
        })));
      } else if (kind === 'choose') {
        view.append(empty('savedConnections', 'savedHint', button('selectConnection', chooseConnection, {
          className:'primary', glyph:'database', 'data-needs-idle':true
        })));
      } else {
        const failed = kind === 'failed';
        const actions = el('div', {class:'line connection-actions'},
          button(failed ? 'retry' : 'reconnect', () => connect(connection).catch(() => {}), {
            className:'primary', glyph:'refresh', 'data-needs-idle':true
          }),
          button('selectConnection', chooseConnection, {'data-needs-idle':true}));
        view.append(empty(failed ? 'testFailed' : 'disconnected', null, [
          el('p', {}, M.engine(connection.engine).name, ' · ', connection.name), actions
        ]));
      }
      return;
    }
    if (S.view === 'query') renderQuery(view);else if (S.view === 'data') renderData(view);else if (S.view === 'structure') renderStructure(view);else if (S.view === 'relations') renderRelations(view);else if (S.view === 'monitoring') renderMonitoring(view);else renderHistory(view);
    updateButtons();
  }
  function empty(title, hint, action) {
    return el('div', {
      class: 'empty'
    }, logo(), el('h2', {}, t(title)), hint && el('p', {}, t(hint)), action);
  }
  function renderQuery(view) {
    const editor = el('div', {
        class: 'query-editor'
      }),
      numbers = el('div', {
        class: 'line-numbers',
        'aria-hidden': 'true'
      }),
      syntax = el('pre', {
        class: 'syntax',
        'aria-hidden': 'true'
      }),
      input = el('textarea', {
        value: sql,
        spellcheck: false,
        'aria-label': 'SQL',
        autocapitalize: 'off',
        autocomplete: 'off',
        wrap: 'off'
      });
    const paint = () => {
      numbers.textContent = Array.from({
        length: Math.max(1, sql.split('\n').length)
      }, (_, i) => i + 1).join('\n');
      paintSql(syntax, sql);
    };
    input.addEventListener('input', () => {
      sql = input.value.slice(0, 131072);
      paint();
      persist();
    });
    input.addEventListener('scroll', () => {
      syntax.scrollTop = input.scrollTop;
      syntax.scrollLeft = input.scrollLeft;
      numbers.scrollTop = input.scrollTop;
    });
    input.addEventListener('keydown', e => {
      if (e.key === 'Tab') {
        e.preventDefault();
        const start = input.selectionStart,
          end = input.selectionEnd;
        input.setRangeText('    ', start, end, 'end');
        input.dispatchEvent(new Event('input'));
      }
      if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
        e.preventDefault();
        executeQuery().catch(() => {});
      }
    });
    editor.append(numbers, el('div', {
      class: 'editor-stack'
    }, syntax, input));
    paint();
    const splitter = el('div', {
      class: 'splitter',
      role: 'separator',
      'aria-orientation': 'horizontal',
      tabIndex: 0,
      'aria-label': 'SQL / ' + t('results')
    });
    splitter.addEventListener('pointerdown', e => {
      const start = e.clientY,
        height = editor.getBoundingClientRect().height,
        available = view.clientHeight;
      splitter.setPointerCapture(e.pointerId);
      const move = event => editor.style.height = Math.max(100, Math.min(available - 130, height + event.clientY - start)) + 'px';
      const up = () => {
        splitter.removeEventListener('pointermove', move);
        splitter.removeEventListener('pointerup', up);
      };
      splitter.addEventListener('pointermove', move);
      splitter.addEventListener('pointerup', up);
    });
    splitter.addEventListener('keydown', e => {
      if (!['ArrowUp', 'ArrowDown'].includes(e.key)) return;
      e.preventDefault();
      editor.style.height = Math.max(100, Math.min(view.clientHeight - 130, editor.clientHeight + (e.key === 'ArrowDown' ? 20 : -20))) + 'px';
    });
    const results = el('section', {
        class: 'results'
      }),
      bar = el('div', {
        class: 'sectionbar'
      });
    for (const key of ['results', 'messages', 'plan']) bar.append(button(key, () => {
      S.resultView = key;
      renderView();
    }, {
      className: S.resultView === key ? 'active' : '',
      glyph: key === 'plan' ? 'tree' : key === 'results' ? 'table' : 'file'
    }));
    bar.append(el('span', {
      class: 'spacer'
    }), button('export', () => exportResult(), {
      glyph: 'download',
      disabled: !S.queryResult
    }));
    results.append(bar);
    if (S.resultView === 'messages') renderMessages(results);else if (S.resultView === 'plan') renderPlan(results);else if (S.queryResult) renderGrid(results, S.queryResult, false);else results.append(empty('noResults', 'queryHint'));
    view.append(editor, splitter, results);
  }
  function paintSql(node, text) {
    node.replaceChildren();
    const regex = /(--[^\n]*|'(?:''|[^'])*'|\b(?:SELECT|FROM|WHERE|ORDER|BY|GROUP|HAVING|LIMIT|OFFSET|AS|JOIN|LEFT|RIGHT|INNER|OUTER|ON|AND|OR|NOT|NULL|IS|INSERT|INTO|VALUES|UPDATE|SET|DELETE|CREATE|ALTER|DROP|TABLE|INDEX|BEGIN|COMMIT|ROLLBACK|RETURNING|WITH|EXPLAIN|ANALYZE|DESC|ASC|DISTINCT|TRUE|FALSE|CASE|WHEN|THEN|ELSE|END)\b|\b\d+(?:\.\d+)?\b)/gi;
    let cursor = 0;
    for (const match of text.matchAll(regex)) {
      node.append(document.createTextNode(text.slice(cursor, match.index)));
      node.append(el('span', {
        class: match[0].startsWith('--') ? 'comment' : match[0].startsWith("'") || /^\d/.test(match[0]) ? 'literal' : 'keyword'
      }, match[0]));
      cursor = match.index + match[0].length;
    }
    node.append(document.createTextNode(text.slice(cursor) + '\n'));
  }
  async function executeQuery() {
    const editor = root.querySelector('.editor-stack textarea');
    const selected = editor && editor.selectionStart !== editor.selectionEnd ? editor.value.slice(editor.selectionStart, editor.selectionEnd) : sql;
    if (!selected.trim()) return;
    const start = performance.now();
    const r = await run('query', {
      sql: selected,
      params: [],
      limit: 1000
    });
    S.queryResult = r.result || r;
    S.resultView = 'results';
    S.messages.unshift({
      text: t('queryResult') + ' · ' + Math.round(performance.now() - start) + ' ms · ' + M.array(S.queryResult.rows).length + ' ' + t('rows')
    });
    renderView();
  }
  async function executePlan(analyze, buffers = false) {
    if (!sql.trim()) return;
    const r = await run('explain', {
      sql,
      analyze,
      buffers,
      confirmed: analyze
    });
    S.plan = r;
    S.view = 'query';
    S.resultView = 'plan';
    renderView();
  }
  function analyzeDialog() {
    const body = el('div', {}, el('p', {}, t('analyzeHint')), el('p', {
      class: 'small mono',
      style: {
        marginTop: '12px'
      }
    }, S.connection?.name + ' / ' + S.connection?.database), el('pre', {
      class: 'statement',
      style: {
        marginTop: '12px',
        maxHeight: '200px',
        overflow: 'auto'
      }
    }, sql));
    const buffers = el('input', {
      type: 'checkbox',
      checked: true
    });
    body.append(el('label', {
      class: 'check-label',
      style: {
        marginTop: '12px'
      }
    }, buffers, t('buffers')));
    openModal(t('analyzeWarning'), body, [button('cancel', closeModal), button('executeAnalyze', () => {
      closeModal();
      executePlan(true, buffers.checked).catch(() => {});
    }, {
      className: 'primary'
    })]);
  }
  function renderMessages(parent) {
    const list = el('div', {
      class: 'message-list'
    });
    for (const msg of S.messages.slice(0, 100)) list.append(el('div', {
      class: 'message' + (msg.error ? ' error' : '')
    }, msg.text));
    if (!S.messages.length) list.append(empty('noItems'));
    parent.append(list);
  }
  function resultObject(result) {
    return {
      columns: M.array(result?.columns).map(c => typeof c === 'string' ? {
        name: c,
        dataType: ''
      } : c),
      rows: M.array(result?.rows),
      affected: result?.affected || 0,
      truncated: !!result?.truncated
    };
  }
  function renderGrid(parent, value, editable, paged = false) {
    const result = resultObject(value),
      cols = result.columns;
    if (!cols.length) {
      parent.append(empty('noRows', 'noRowsHint'));
      return;
    }
    const wrap = el('div', {
      class: 'grid-wrap',
      role: 'grid',
      'aria-label': t(editable ? 'data' : 'results'),
      'aria-rowcount': result.rows.length + 1,
      'aria-colcount': cols.length + 1,
      tabIndex: 0
    });
    wrap.style.setProperty('--columns', cols.length);
    const header = el('div', {
      class: 'grid-header',
      role: 'row'
    }, el('div', {
      role: 'columnheader'
    }, '#'));
    for (const c of cols) header.append(el('div', {
      role: 'columnheader',
      title: c.dataType || ''
    }, c.name));
    const spacer = el('div', {
        class: 'grid-spacer',
        style: {
          height: (result.rows.length + (editable ? S.inserts.length : 0)) * 32 + 'px'
        }
      }),
      layer = el('div', {
        class: 'grid-layer'
      });
    spacer.append(layer);
    wrap.append(header, spacer);
    const paint = () => {
      const restoreCellFocus = wrap.contains(document.activeElement) && document.activeElement.hasAttribute('data-column');
      const length = result.rows.length + (editable ? S.inserts.length : 0),
        range = M.windowRange(length, Math.max(0, wrap.scrollTop - 34), wrap.clientHeight);
      spacer.style.height = range.total + 'px';
      layer.style.transform = 'translateY(' + range.start * 32 + 'px)';
      layer.replaceChildren();
      for (let index = range.start; index < range.end; index++) {
        const inserted = index >= result.rows.length,
          record = inserted ? S.inserts[index - result.rows.length] : null,
          row = inserted ? cols.map(c => record[c.name] ?? null) : result.rows[index];
        const line = el('div', {
          class: 'grid-row' + (S.selectedRow === index ? ' selected' : '') + (S.deletes.has(index) ? ' deleted' : '') + (inserted ? ' inserted' : ''),
          role: 'row',
          'aria-rowindex': index + 2,
          onclick: event => {
            S.selectedRow = index;
            const column = event.target.closest('[data-column]');
            if(column)S.focusColumn=Number(column.dataset.column);
            for(const rendered of layer.children)rendered.classList.toggle('selected',Number(rendered.getAttribute('aria-rowindex'))===index+2);
            if(column)focusGridCell(index,S.focusColumn);
            updateDataActions();
          }
        });
        line.append(el('div', {
          class: 'grid-cell number',
          role: 'rowheader'
        }, inserted ? '+' : (paged ? S.offset : 0) + index + 1));
        const firstColumn = Math.max(0,Math.floor((wrap.scrollLeft-46)/130)-1);
        const lastColumn = Math.min(cols.length,Math.ceil((wrap.scrollLeft+wrap.clientWidth-46)/130)+1);
        for (let ci=firstColumn;ci<lastColumn;ci++) {
          const c=cols[ci];
          const changed = S.updates.get(index)?.[c.name],
            hasChanged = S.updates.has(index) && Object.hasOwn(S.updates.get(index), c.name),
            v = hasChanged ? changed : row?.[ci];
          line.append(el('div', {
            class: 'grid-cell' + (v == null ? ' null' : '') + (hasChanged ? ' changed' : ''),
            role: 'gridcell',
            tabIndex: -1,
            'data-column': ci,
            style: {gridColumn:ci+2},
            title: M.cell(v),
            ondblclick: () => editable && editCell(index, c, v, inserted),
            onkeydown: e => {
              if (editable && e.key === 'Enter') {
                e.preventDefault();
                editCell(index, c, v, inserted);
              }
            }
          }, M.cell(v)));
        }
        layer.append(line);
      }
      if(restoreCellFocus)focusGridCell(S.selectedRow,S.focusColumn);
    };
    let frame;
    wrap.addEventListener('scroll', () => {
      if (!frame) frame = requestAnimationFrame(() => {
        frame = null;
        paint();
      });
    });
    function focusGridCell(row,column) {
      wrap.querySelector('[aria-rowindex="'+(row+2)+'"] [data-column="'+column+'"]')?.focus({preventScroll:true});
    }
    wrap.addEventListener('keydown', e => {
      if (['ArrowDown', 'ArrowUp','ArrowLeft','ArrowRight'].includes(e.key)) {
        e.preventDefault();
        const row = Math.max(0,S.selectedRow), length=result.rows.length+(editable?S.inserts.length:0);
        S.selectedRow = Math.max(0, Math.min(length - 1,row+(e.key==='ArrowDown'?1:e.key==='ArrowUp'?-1:0)));
        S.focusColumn=Math.max(0,Math.min(cols.length-1,S.focusColumn+(e.key==='ArrowRight'?1:e.key==='ArrowLeft'?-1:0)));
        const top=S.selectedRow*32, left=46+S.focusColumn*130;
        if(top<wrap.scrollTop)wrap.scrollTop=top;
        else if(top+66>wrap.scrollTop+wrap.clientHeight)wrap.scrollTop=top+66-wrap.clientHeight;
        if(left<wrap.scrollLeft)wrap.scrollLeft=Math.max(0,left-46);
        else if(left+130>wrap.scrollLeft+wrap.clientWidth)wrap.scrollLeft=left+130-wrap.clientWidth;
        paint();
        focusGridCell(S.selectedRow,S.focusColumn);
        updateDataActions();
      } else if(e.key==='Enter'&&document.activeElement===wrap&&result.rows.length){
        e.preventDefault();S.selectedRow=Math.max(0,S.selectedRow);paint();focusGridCell(S.selectedRow,S.focusColumn);
      }
    });
    gridObserver = new ResizeObserver(paint);
    gridObserver.observe(wrap);
    parent.append(wrap);
    const footer = el('div', {
      class: 'grid-footer'
    }, el('span', {}, result.rows.length + ' ' + t('rows')), result.truncated && el('span', {
      class: 'badge'
    }, t('limited')), el('span', {
      class: 'access-label'
    }, t(S.connection?.readOnly === false ? 'readWrite' : 'readOnly')), el('span', {
      class: 'spacer'
    }));
    if (paged) {
      footer.append(button('previous', () => page(-1), {
        glyph: 'chevron',
        disabled: S.offset === 0 || S.busy
      }), el('span', {}, t('page') + ' ' + (Math.floor(S.offset / S.pageSize) + 1)), button('following', () => page(1), {
        glyph: 'chevron',
        disabled: value.hasMore === false || (!value.hasMore && result.rows.length < S.pageSize) || S.busy
      }));
    }
    parent.append(footer);
    requestAnimationFrame(paint);
  }
  async function selectTable(table) {
    if (dirty() && !(await confirmDialog(t('discardDrafts'), t('unsavedHint')))) return;
    clearDrafts();
    S.table = table;
    S.offset = 0;
    S.view = S.view === 'structure' ? 'structure' : 'data';
    S.filter = '';
    await loadStructure();
    if (S.view === 'data') await loadData();
    renderNavigator();
    if (matchMedia('(max-width:650px)').matches) {
      S.navCollapsed = true;
      renderNavigator();
    }
  }
  async function loadStructure() {
    if (!S.table) return;
    S.structure = await run('structure', {
      schema: S.table.schema,
      table: S.table.name
    });
    renderView();
  }
  async function loadData() {
    if (!S.table) return;
    let filter = {};
    if (S.filter.trim()) {
      try {
        filter = JSON.parse(S.filter);
      } catch {
        notify(t('invalidJson'), true);
        return;
      }
    }
    const r = await run('data', {
      schema: S.table.schema,
      table: S.table.name,
      offset: S.offset,
      limit: S.pageSize,
      filter
    });
    S.result = r.result || r;
    clearDrafts();
    renderView();
  }
  async function page(direction) {
    if (dirty() && !(await confirmDialog(t('discardDrafts'), t('unsavedHint')))) return;
    S.offset = Math.max(0, S.offset + direction * S.pageSize);
    await loadData();
  }
  function renderData(view) {
    if (!S.table) {
      view.append(empty('selectTable'));
      return;
    }
    const editable = dataEditable();
    const filter = button('filter', filterDialog,{glyph:'search',className:S.filter?'active':'',disabled:S.busy});
    const pages = el('select', {
      'aria-label': t('rows'),
      onchange: e => {
        S.pageSize = Number(e.target.value);
        S.offset = 0;
        loadData().catch(() => {});
      }
    });
    for (const count of [50, 100, 250, 500]) pages.append(el('option', {
      value: count,
      selected: count === S.pageSize
    }, count));
    view.append(el('div', {
      class: 'tablebar'
    }, icon('table'), el('strong', {
      class: 'mono truncate'
    }, S.table.name), el('span', {
      class: 'spacer'
    }), filter, S.filter && iconButton('clearFilter', () => {
      S.offset = 0; S.filter=''; loadData().catch(()=>{});
    }, 'close', S.busy), pages, iconButton('refresh', () => loadData().catch(() => {}), 'refresh', S.busy), button('export', exportResult, {
      glyph: 'download',
      disabled: !S.result
    })));
    const bar = el('div', {
      class: 'sectionbar'
    }, button('addRow', () => addRow(), {
      glyph: 'add',
      disabled: !editable || S.busy
    }), button('deleteRow', deleteRow, {
      glyph: 'trash',
      disabled: !editable || S.selectedRow < 0 || S.busy,
      'data-delete-row': true
    }), el('span', {
      class: 'spacer'
    }), button('discardDrafts', () => {
      clearDrafts();
      renderView();
    }, {
      disabled: !dirty() || S.busy,
      'data-discard': true
    }), button('review', () => reviewChanges(), {
      glyph: 'check',
      className: 'primary',
      disabled: !dirty() || !editable || S.busy,
      'data-review': true
    }));
    view.append(bar);
    if (dirty()) view.append(el('div', {
      class: 'draft-bar'
    }, t('localDrafts') + ' · ' + M.changes(resultObject(S.result).rows, resultObject(S.result).columns, S.updates, S.inserts, S.deletes).length));
    if (!editable) {
      const reason = S.connection?.readOnly !== false ? 'readOnlyHint'
        : S.structure?.writeSafety === 'non-transactional' ? 'non_transactional_table_read_only'
        : S.structure?.writeSafety === 'unknown' ? 'transaction_safety_unknown' : 'noPrimaryKey';
      view.append(el('div', {class: 'draft-bar muted'}, t(reason)));
    }
    if (S.result) renderGrid(view, S.result, editable, true);else view.append(empty('noRows'));
  }
  function dataEditable() {
    return S.connected && S.connection?.readOnly === false && S.structure?.editable !== false && M.array(S.structure?.columns).some(c => c.primaryKey);
  }
  function filterDialog() {
    const current = S.filter ? JSON.parse(S.filter) : {};
    const column = el('select',{'aria-label':t('filterColumn')});
    for (const c of M.array(S.structure?.columns)) column.append(el('option',{value:c.name,selected:c.name===current.column},c.name));
    const value = el('input',{value:current.value==null?'':M.cell(current.value),'aria-label':t('filterValue')});
    const nullable = el('input',{type:'checkbox',checked:Object.hasOwn(current,'value')&&current.value===null});
    const body = el('div',{class:'fields'},el('label',{class:'field-label'},t('filterColumn'),column),el('label',{class:'field-label'},t('filterValue'),value),el('label',{class:'check-label full'},nullable,t('nullValue')));
    openModal(t('filter'),body,[button('cancel',closeModal),button('applyFilter',async()=>{
      try {
        const c = M.array(S.structure?.columns).find(c=>c.name===column.value);
        if(!c) return;
        const filter = JSON.stringify({column:c.name,value:M.parseCell(value.value,c.dataType,nullable.checked)});
        if(dirty() && !await confirmDialog(t('discardDrafts'),t('unsavedHint')))return;
        S.filter=filter;S.offset=0;closeModal();await loadData();
      }catch(error){notify(errorText(error.message||error),true);}
    },{className:'primary'})]);
  }
  function updateDataActions() {
    const d = root.querySelector('[data-delete-row]');
    if (d) d.disabled = S.selectedRow < 0 || S.busy || !dataEditable();
    const r = root.querySelector('[data-review]');
    if (r) r.disabled = !dirty() || S.busy || !dataEditable();
    const c = root.querySelector('[data-discard]');
    if (c) c.disabled = !dirty() || S.busy;
  }
  function editCell(index, column, value, inserted) {
    if (S.deletes.has(index) || !dataEditable() || S.busy) return;
    if(value && typeof value==='object' && value.truncated===true){notify(t('truncated_cell_not_editable'),true);return;}
    const input = el('textarea', {
        value: value == null ? '' : M.cell(value),
        spellcheck: false,
        'aria-label': t('value')
      }),
      nullInput = el('input', {
        type: 'checkbox',
        checked: value == null
      });
    const body = el('div', {
      class: 'cell-editor'
    }, el('p', {
      class: 'mono small',
      style: {
        marginBottom: '12px'
      }
    }, S.table.name + '.' + column.name + ' · ' + (column.dataType || '')), input, el('label', {
      class: 'check-label',
      style: {
        marginTop: '12px'
      }
    }, nullInput, t('nullValue')));
    openModal(t('editCell'), body, [button('cancel', closeModal), button('save', () => {
      try {
        const next = M.parseCell(input.value, column.dataType || '', nullInput.checked);
        if (inserted) S.inserts[index - resultObject(S.result).rows.length][column.name] = next;else {
          if (!S.updates.has(index)) S.updates.set(index, {});
          S.updates.get(index)[column.name] = next;
        }
        closeModal();
        renderView();
      } catch (e) {
        notify(errorText(e.message), true);
      }
    }, {
      className: 'primary'
    })]);
    input.focus();
  }
  function addRow() {
    const fields = el('div', {
        class: 'row-fields'
      }),
      inputs = [];
    for (const c of M.array(S.structure?.columns)) {
      const input = el('input', {
          placeholder: c.default || '',
          'aria-label': c.name
        }),
        setNull = el('input', {
          type: 'checkbox'
        });
      const label = el('label', {
        class: 'field-label'
      }, el('span', {
        class: 'line'
      }, c.primaryKey && icon('key'), c.name, el('small', {}, c.dataType)), input, el('span', {
        class: 'check-label'
      }, setNull, t('nullValue')));
      fields.append(label);
      inputs.push({
        column: c,
        input,
        setNull
      });
    }
    const body = el('div', {}, el('p', {
      class: 'small',
      style: {
        marginBottom: '14px'
      }
    }, t('insertHint')), fields);
    openModal(t('addRow'), body, [button('cancel', closeModal), button('add', () => {
      const values = {};
      try {
        for (const f of inputs) {
          if (f.setNull.checked) values[f.column.name] = null;else if (f.input.value !== '') values[f.column.name] = M.parseCell(f.input.value, f.column.dataType || '', false);
        }
        S.inserts.push(values);
        closeModal();
        renderView();
      } catch (e) {
        notify(errorText(e.message), true);
      }
    }, {
      className: 'primary'
    })]);
  }
  function deleteRow() {
    if (S.selectedRow < 0 || !dataEditable() || S.busy) return;
    const index = S.selectedRow,
      existing = resultObject(S.result).rows.length;
    if (index >= existing) S.inserts.splice(index - existing, 1);else if (S.deletes.has(index)) S.deletes.delete(index);else S.deletes.add(index);
    renderView();
  }
  async function reviewChanges() {
    const result = resultObject(S.result),
      changes = M.changes(result.rows, result.columns, S.updates, S.inserts, S.deletes);
    if (!changes.length) return;
    try {
      const review = await run('review_changes', {
        schema: S.table.schema,
        table: S.table.name,
        changes
      });
      const body = el('div', {}, el('p', {
        style: {
          marginBottom: '12px'
        }
      }, t('reviewHint')), el('p', {
        class: 'small mono',
        style: {
          marginBottom: '12px'
        }
      }, S.connection.name + ' / ' + S.connection.database));
      const list = el('div', {
        class: 'sql-review'
      });
      for (const statement of M.array(review.statements)) list.append(el('section', {
        class: 'statement'
      }, el('code', {}, statement.sql), el('pre', {}, t('parameters') + ': ' + JSON.stringify(statement.params))));
      body.append(list);
      openModal(t('review'), body, [button('cancel', closeModal), button('apply', async () => {
        try {
          await run('apply_changes', {
            reviewId: review.reviewId
          });
          closeModal();
          clearDrafts();
          await loadData();
        } catch {}
      }, {
        className: 'primary'
      })]);
    } catch {}
  }
  function renderStructure(view) {
    if (!S.table) {
      view.append(empty('selectTable'));
      return;
    }
    const bar = el('div', {
      class: 'sectionbar'
    }, icon('table'), el('strong', {
      class: 'mono'
    }, S.table.name), el('span', {
      class: 'spacer'
    }));
    for (const key of ['columns', 'indexes', 'constraints', 'triggers']) bar.append(button(key, () => {
      S.structureView = key;
      renderView();
    }, {
      className: S.structureView === key ? 'active' : ''
    }));
    bar.append(iconButton('refresh', () => loadStructure().catch(() => {}), 'refresh', S.busy));
    view.append(bar);
    const content = el('div', {
        class: 'scroll-content'
      }),
      data = S.structure || {};
    if (S.structureView === 'columns') {
      const table = el('table', {
          class: 'info-table'
        }),
        head = el('tr', {});
      for (const k of ['field', 'type', 'nullable', 'default', 'key']) head.append(el('th', {
        scope: 'col'
      }, t(k)));
      table.append(el('thead', {}, head));
      const body = el('tbody', {});
      for (const c of M.array(data.columns)) body.append(el('tr', {}, el('td', {
        class: 'mono'
      }, c.name), el('td', {
        class: 'mono'
      }, c.dataType), el('td', {}, t(c.nullable ? 'yes' : 'no')), el('td', {
        class: 'mono'
      }, M.cell(c.default)), el('td', {
        class: 'key'
      }, c.primaryKey ? icon('key') : '')));
      table.append(body);
      content.append(table);
    } else {
      let items = S.structureView === 'constraints' ? M.array(data.constraints || data.foreignKeys) : M.array(data[S.structureView]);
      if (!items.length) content.append(empty('noItems'));
      for (const item of items) {
        const section = el('section', {
          class: 'statement',
          style: {
            marginBottom: '12px'
          }
        }, el('div', {
          class: 'line'
        }, icon(S.structureView === 'constraints' ? 'link' : 'file'), el('strong', {}, item.name || item.sql || '')), el('pre', {
          style: {
            marginTop: '9px'
          }
        }, JSON.stringify(item, null, 2)));
        content.append(section);
      }
    }
    view.append(content);
  }
  function renderRelations(view) {
    const search = el('input', {
      placeholder: t('findTable'),
      'aria-label': t('findTable'),
      oninput: e => {
        for (const node of view.querySelectorAll('.entity')) node.hidden = !node.dataset.name.toLowerCase().includes(e.target.value.toLowerCase());
      }
    });
    view.append(el('div', {
      class: 'tablebar'
    }, el('strong', {}, t('relations')), el('span', {
      class: 'spacer'
    }), search, button('fit', () => {
      S.zoom = 1;
      renderView();
    }, {
      glyph: 'fit'
    }), button('export', () => exportJson(S.relations, 'kepler-relations.json'), {
      glyph: 'download',
      disabled: !S.relations
    })));
    const relations = S.relations;
    if (!relations) {
      view.append(empty('noItems'));
      return;
    }
    const tables = M.array(relations.tables),
      edges = M.array(relations.relationships);
    if (!tables.length) {
      view.append(empty('noItems'));
      return;
    }
    const viewport = el('div', {
        class: 'graph-viewport'
      }),
      canvas = el('div', {
        class: 'graph-canvas'
      });
    const positions = new Map(), width = 290;
    let graphHeight = 35;
    for (let row = 0; row < tables.length; row += 3) {
      const group = tables.slice(row,row+3);
      for (const [column,table] of group.entries()) positions.set((table.schema || '') + '.' + table.name, {x:40+column*width,y:graphHeight,table});
      graphHeight += Math.max(...group.map(table=>Math.max(100,43+M.array(table.columns).length*29)))+60;
    }
    canvas.style.width = Math.max(840, Math.min(tables.length, 3) * width + 70) + 'px';
    canvas.style.height = Math.max(520, graphHeight + 10) + 'px';
    canvas.style.transform = 'scale(' + S.zoom + ')';
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.classList.add('graph-lines');
    canvas.append(svg);
    for (const [i, edge] of edges.entries()) {
      const from = positions.get((edge.referencedSchema || '') + '.' + edge.referencedTable),
        to = positions.get((edge.schema || '') + '.' + edge.table);
      if (!from || !to) continue;
      const fi = Math.max(0, M.array(from.table.columns).findIndex(c => c.name === M.array(edge.referencedColumns)[0])),
        ti = Math.max(0, M.array(to.table.columns).findIndex(c => c.name === M.array(edge.columns)[0]));
      const x1 = from.x + 238,
        y1 = from.y + 57 + fi * 29,
        x2 = to.x,
        y2 = to.y + 57 + ti * 29,
        middle = (x1 + x2) / 2;
      const p = document.createElementNS(svg.namespaceURI, 'path');
      p.setAttribute('d', `M${x1} ${y1}H${middle}V${y2}H${x2}`);
      p.classList.toggle('selected', S.selectedRelation === i);
      p.addEventListener('click', () => {
        S.selectedRelation = i;
        renderView();
      });
      svg.append(p);
      for (const [x, y, text] of [[x1 + 8, y1 - 9, '1'], [x2 - 15, y2 - 9, 'N']]) {
        const n = document.createElementNS(svg.namespaceURI, 'text');
        n.setAttribute('x', x);
        n.setAttribute('y', y);
        n.textContent = text;
        svg.append(n);
      }
    }
    for (const {
      x,
      y,
      table
    } of positions.values()) {
      const selected = edges[S.selectedRelation];
      const card = el('section', {
        class: 'entity' + (selected && (selected.table === table.name || selected.referencedTable === table.name) ? ' selected' : ''),
        'data-name': table.name,
        style: {
          left: x + 'px',
          top: y + 'px'
        }
      });
      const heading = el('h3', {}, icon('table'), el('span', {
        class: 'truncate'
      }, table.name), iconButton('data', () => selectTable(table).catch(() => {}), 'arrow', S.busy));
      card.append(heading);
      for (const c of M.array(table.columns)) card.append(el('div', {
        class: 'field'
      }, el('span', {
        class: 'key'
      }, c.primaryKey ? icon('key') : edges.some(e => e.table === table.name && M.array(e.columns).includes(c.name)) ? icon('link') : ''), el('span', {
        class: 'truncate'
      }, c.name), el('span', {
        class: 'type'
      }, c.dataType)));
      canvas.append(card);
    }
    viewport.append(canvas, el('div', {
      class: 'graph-tools'
    }, iconButton('remove', () => {
      S.zoom = Math.max(.4, S.zoom - .1);
      renderView();
    }, 'minus'), el('span', {
      class: 'small'
    }, Math.round(S.zoom * 100) + '%'), iconButton('add', () => {
      S.zoom = Math.min(1.6, S.zoom + .1);
      renderView();
    }, 'add'), iconButton('fit', () => {
      S.zoom = 1;
      renderView();
    }, 'fit')));
    view.append(viewport);
    if (S.selectedRelation != null && edges[S.selectedRelation]) {
      const e = edges[S.selectedRelation],
        dl = el('dl', {});
      for (const [label, value] of [[t('foreignKey'), e.name], [t('table'), e.table + '.' + M.array(e.columns).join(', ') + ' → ' + e.referencedTable + '.' + M.array(e.referencedColumns).join(', ')], [t('onDelete'), e.onDelete], [t('onUpdate'), e.onUpdate]]) dl.append(el('dt', {}, label), el('dd', {}, value || '—'));
      view.append(el('section', {
        class: 'inspector'
      }, el('strong', {}, t('details')), dl));
    }
  }
  function renderPlan(parent) {
    if (!S.plan) {
      parent.append(empty('noItems'));
      return;
    }
    const p = S.plan,
      bar = el('div', {
        class: 'sectionbar'
      }, el('span', {
        class: 'badge'
      }, t(p.analyze ? 'actual' : 'estimated')), el('span', {
        class: 'spacer'
      }));
    for (const key of ['map', 'tree', 'JSON']) bar.append(button(key, () => {
      S.planView = key;
      renderView();
    }, {
      label: key === 'JSON' ? 'JSON' : t(key),
      className: S.planView === key ? 'active' : ''
    }));
    parent.append(bar, el('div', {
      class: 'draft-bar muted'
    }, t(p.analyze ? 'actualHint' : 'estimatedHint')));
    const nodes = p.format === 'sqlserver-xml' ? xmlPlanNodes(p.plan) : M.planNodes(p.plan,p.format);
    if (S.planView === 'JSON') {
      parent.append(el('pre', {
        class: 'scroll-content mono'
      }, formattedPlan(p.plan)));
      return;
    }
    if (!nodes.length) {
      parent.append(el('pre', {
        class: 'scroll-content mono'
      }, formattedPlan(p.plan || p.result)));
      return;
    }
    const content = el('div', {
        class: S.planView === 'map' ? 'scroll-content' : 'plan-tree'
      }),
      container = S.planView === 'map' ? el('div', {
        class: 'plan-map'
      }) : content;
    for (const n of nodes) {
      const metric = (p.analyze ? [n.actualTime==null?'':n.actualTime+' ms',n.actualRows==null?'':n.actualRows+' '+t('rows'),n.loops==null?'':'× '+n.loops] : [n.cost==null?'':t('cost')+' '+n.cost,n.rows==null?'':n.rows+' '+t('rows')]).filter(Boolean).join(' · ');
      const node = el('button', {
        type: 'button',
        class: (S.planView === 'map' ? '' : 'plan-node ') + (S.selectedPlan === n.id ? 'active' : ''),
        style: {
          '--depth': n.depth
        },
        onclick: () => {
          S.selectedPlan = n.id;
          renderView();
        }
      }, el('strong', {}, n.label), n.relation && el('span', {
        class: 'muted small'
      }, n.relation), el('span', {
        class: 'metric'
      }, metric));
      if (S.planView === 'map') {
        const branch = el('div',{class:'plan-branch','data-plan-id':n.id},node,el('div',{class:'plan-children'}));
        const ancestor = container.querySelector('[data-plan-id="'+n.parent+'"] > .plan-children');
        (ancestor || container).append(branch);
      } else container.append(node);
    }
    if (S.planView === 'map') content.append(container);
    parent.append(content);
    const selected = nodes.find(n => n.id === S.selectedPlan);
    if (selected) {
      const inspector = el('div', {
          class: 'inspector'
        }, el('strong', {}, selected.label)),
        dl = el('dl', {});
      for (const [key, value] of Object.entries(selected.raw).filter(([k, v]) => k !== 'Plans' && typeof v !== 'object')) dl.append(el('dt', {}, key), el('dd', {}, M.cell(value)));
      inspector.append(dl);
      parent.append(inspector);
    }
  }
  function formattedPlan(value) {
    if(typeof value==='string') return value;
    if(Array.isArray(value?.rows))return value.rows.map(row=>M.array(row).map(M.cell).join('\t')).join('\n');
    return JSON.stringify(value,null,2);
  }
  function xmlPlanNodes(value) {
    if(typeof value!=='string' || /<!DOCTYPE|<!ENTITY/i.test(value))return[];
    const doc = new DOMParser().parseFromString(value,'application/xml');
    if(doc.getElementsByTagName('parsererror').length)return[];
    const operations=[...doc.getElementsByTagNameNS('*','RelOp')].slice(0,1000),ids=new Map(operations.map((node,id)=>[node,id]));
    const ancestor=node=>{let parent=node.parentElement;while(parent && parent.localName!=='RelOp')parent=parent.parentElement;return parent;};
    const number=(node,key)=>node.hasAttribute(key)?Number(node.getAttribute(key)):undefined;
    return operations.map((node,id)=>{
      const parent=ancestor(node);let depth=0,position=parent;while(position&&depth<64){depth++;position=ancestor(position);}
      const counters=[...node.getElementsByTagNameNS('*','RunTimeCountersPerThread')].filter(counter=>ancestor(counter)===node);
      const sums=key=>{const values=counters.map(counter=>number(counter,key)).filter(value=>value!==undefined);return values.length?values.reduce((a,b)=>a+b,0):undefined;};
      const times=counters.map(counter=>number(counter,'ActualElapsedms')).filter(value=>value!==undefined);
      return{id,parent:ids.get(parent)??-1,depth,label:node.getAttribute('PhysicalOp')||node.getAttribute('LogicalOp')||'RelOp',cost:number(node,'EstimatedTotalSubtreeCost'),rows:number(node,'EstimateRows'),actualRows:sums('ActualRows'),actualTime:times.length?Math.max(...times):undefined,loops:sums('ActualExecutions'),raw:Object.fromEntries([...node.attributes].map(attribute=>[attribute.name,attribute.value]))};
    });
  }
  function renderMonitoring(view) {
    view.append(el('div', {
      class: 'sectionbar'
    }, el('strong', {}, t('monitoring')), el('span', {
      class: 'spacer'
    }), button('refresh', async () => {
      try {
        S.monitoring = await run('monitoring');
        renderView();
      } catch {}
    }, {
      glyph: 'refresh',
      disabled: S.busy
    }), button('newTable', () => adminSql('table'), {
      glyph: 'add',
      disabled: S.connection?.readOnly !== false
    }), button('newSchema', () => adminSql('schema'), {
      glyph: 'folder',
      disabled: S.connection?.readOnly !== false
    }), button('sqlReview', () => adminSql('sql'), {
      glyph: 'terminal',
      disabled: S.connection?.readOnly !== false || S.busy
    })));
    const r = S.monitoring?.result || S.monitoring;
    if (r?.columns) renderGrid(view, r, false);else view.append(el('pre', {
      class: 'scroll-content mono'
    }, JSON.stringify(r || {}, null, 2)));
  }
  function adminSql(kind) {
    const statement = el('textarea', {class:'mono',value:kind === 'table' ? 'CREATE TABLE new_table (\n    id INTEGER PRIMARY KEY\n);' : kind === 'schema' ? 'CREATE SCHEMA new_schema;' : '', 'aria-label':'SQL',spellcheck:false,style:{minHeight:'160px'}});
    const body = el('div', {}, el('p',{class:'small',style:{marginBottom:'14px'}},t('sqlHint')), statement);
    openModal(t('administration'),body,[button('cancel',closeModal),button('sqlReview',async()=>{
      if (!statement.value.trim()) return;
      try {
        const review = await run('admin_review',{sql:statement.value});
        const reviewed = el('div',{},el('p',{},t(review.implicitCommit?'implicitCommit':'reviewHint')));
        for (const item of M.array(review.statements)) reviewed.append(el('pre',{class:'statement',style:{marginTop:'14px'}},item.sql));
        openModal(t('generatedSql'),reviewed,[button('cancel',closeModal),button('applyDdl',async()=>{
          try { await run('admin_apply',{reviewId:review.reviewId,confirmed:true});closeModal();await loadSchema();renderView();notify(t('saved')); } catch {}
        },{className:review.implicitCommit?'danger secondary':'primary'})]);
      } catch {}
    },{className:'primary'})]);
  }
  function renderHistory(view) {
    const content = el('div', {
      class: 'scroll-content'
    });
    if (!S.history.length) {
      content.append(empty('noItems'));
    }
    for (const entry of S.history) {
      const text = typeof entry === 'string' ? entry : entry.sql || entry.query || '';
      content.append(el('div', {
        class: 'history-row'
      }, icon('history'), el('div',{},el('pre', {}, text || entry.operation || ''),el('span',{class:'small muted'},(entry.elapsedMs??'—')+' ms · '+(entry.rows??0)+' '+t('rows'))), text && button('useQuery', () => {
        sql = text;
        S.view = 'query';
        renderView();
        persist();
      }, {
        glyph: 'arrow'
      })));
    }
    view.append(content);
  }
  function exportResult() {
    const source = S.view === 'query' ? S.queryResult : S.result;
    if (!source) return;
    const result = resultObject(source);
    host.postMessage({
      action: 'export',
      name: (S.table?.name || 'kepler-result') + '.csv',
      body: M.csv(result)
    });
  }
  function exportJson(value, name) {
    host.postMessage({
      action: 'export',
      name,
      body: JSON.stringify(value, null, 2)
    });
  }
  function openModal(title, body, actions = []) {
    priorFocus = document.activeElement;
    modal.replaceChildren(el('header', {
      class: 'modal-heading'
    }, logo(), el('h1', {}, title), iconButton('close', closeModal, 'close')), el('section', {
      class: 'modal-body'
    }, body), el('footer', {
      class: 'modal-footer'
    }, el('span', {
      class: 'spacer'
    }), actions));
    if (!modal.open) modal.showModal();
    requestAnimationFrame(() => {
      if (!modal.open || !body.isConnected) return;
      const active = document.activeElement;
      if (!modal.contains(active) || active === modal || active?.matches('.modal-heading .icon')) modal.querySelector('input,textarea,button:not(.icon)')?.focus();
    });
  }
  function closeModal() {
    if (!modal.open) return;
    modal.close();
    wizard = null;
    priorFocus?.focus?.();
  }
  function confirmDialog(title, message, danger = false) {
    return new Promise(resolve => {
      let settled = false;
      const body = el('p', {}, message);
      const finish = value => {
        if (settled) return;
        settled = true;
        modal.removeEventListener('close', cancel);
        closeModal();
        resolve(value);
      };
      const cancel = () => {
        // A previous dialog can queue its close event before this one opens.
        if (modal.open && body.isConnected) return;
        if (!settled) {
          settled = true;
          modal.removeEventListener('close', cancel);
          resolve(false);
        }
      };
      openModal(title, body, [button('cancel', () => finish(false)), button('yes', () => finish(true), {
        className: danger ? 'danger secondary' : 'primary'
      })]);
      modal.addEventListener('close', cancel);
    });
  }
  modal.addEventListener('cancel', () => {
    wizard = null;
  });
  function field(label, value, type = 'text', options = {}) {
    const input = el(type === 'textarea' ? 'textarea' : 'input', {
      type: type === 'textarea' ? undefined : type,
      value: value ?? '',
      'aria-label': t(label),
      ...options
    });
    return {
      input,
      node: el('label', {
        class: 'field-label'
      }, t(label), input)
    };
  }
  async function openFileAccess() {
    if (S.busy) return;
    const grants = M.array(await request('file_grants'));
    const body = el('div', {class:'file-grants'});
    if (!grants.length) body.append(el('p', {class:'muted'}, t('noFileGrants')));
    for (const grant of grants) {
      const kind = {sqlite_read:'sqliteReadAccess',sqlite_write:'sqliteWriteAccess',read_file:'localReadAccess',oracle_client:'oraclePath'}[grant.kind];
      const details = el('div', {class:'grow'}, el('code', {}, String(grant.path || '')), el('p', {class:'small muted'}, kind ? t(kind) : t('fileAccess')));
      if (grant.available === false) details.append(el('p', {class:'small'}, t('unavailableFile')));
      body.append(el('div', {class:'line file-grant'}, details, button('revokeAccess', async () => {
        if (S.busy) return;
        const warning = t('revokeFileHint') + (S.transaction.state === 'unknown' ? '\n\n' + t('transaction_outcome_unknown') : '');
        if (!(await confirmDialog(t('revokeAccess'), warning, true))) return;
        try {
          if (S.connected) await disconnect();
          if (S.connected || S.busy) return;
          await request('prepare_restart', {state:persistNow()});
          host.postMessage({action:'strata_revoke_files', keys:[String(grant.key)]});
        } catch (error) { notify(errorText(error), true); }
      }, {className:'danger secondary'})));
    }
    openModal(t('manageFiles'), body, [button('close', closeModal)]);
  }
  function chooseConnection() {
    connectionPicker('selectConnection', 'database', config => connect(config).catch(() => {}));
  }
  function linkConnection() {
    connectionPicker('linkMission', 'link', (_, link) => window.jdeLinks.send('mission', 'attach', link));
  }
  function connectionPicker(title, glyph, select) {
    const list = el('div');
    for (const config of S.connections) {
      const link = M.connectionLink(config);
      if (!link) continue;
      const item = button(title, () => {
        closeModal();
        select(config, link);
      }, {label:title === 'linkMission' ? link.label : config.name, className:'tree-row connection'});
      item.prepend(engineLogo(config.engine));
      item.append(el('span', {class:'spacer'}), icon(glyph));
      list.append(item);
    }
    openModal(t(title), list, [button('cancel', closeModal)]);
  }
  function receiveLink({source, type, data}) {
    if (modal.open) {
      // Keep pending confirmations, including unsaved edits, intact.
      let note = modal.querySelector('[data-link-notice]');
      if (!note) {
        note = el('p', {role:'status', class:'small', 'data-link-notice':true}, t('finishFirst'));
        modal.querySelector('.modal-body')?.prepend(note);
      }
      note.scrollIntoView({block:'nearest'});
      return;
    }
    if (S.busy) return notify(t('busy'), true);
    if (source === 'buran' && type === 'connection') {
      const draft = M.containerDraft(data);
      if (!draft) return notify(t('invalid_connection'), true);
      openWizard(draft);
    } else if (source === 'mission' && type === 'resource' && data?.type === 'connection') {
      const config = currentConnection(data.id);
      if (!config) return notify(t('missingLink'), true);
      // Resolving a reference must not even retrieve saved secrets.
      const body = el('div', {class:'tree-row'}, engineLogo(config.engine),
        el('span', {class:'grow'}, M.engine(config.engine).name, ' · ', config.name));
      openModal(t('connection'), body, [
        button('edit', () => { closeModal(); openWizard(config); }, {glyph:'gear'}),
        S.connection?.id === config.id && S.connected ? button('close', closeModal) :
          button('connect', () => { closeModal(); connect(config).catch(() => {}); }, {className:'primary'})
      ]);
    }
  }
  function openWizard(source) {
    wizard = {
      step: source ? 1 : 0,
      config: {
        ...M.config(source || {
          engine: 'postgres'
        }),
        password: '',
        tls: {
          ...M.config(source || {
            engine: 'postgres'
          }).tls,
          privateKeyPem: ''
        }
      },
      sourceId: source?.id || null,
      saveSecret: false,
      secret: {},
      testResult: null,
      restartRequired: false
    };
    if (!wizard.config.id) wizard.config.id = 'db-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 7);
    renderWizard();
    const opened = wizard;
    if (source?.id) request('get_secret',{id:source.id}).then(result=>{
      if(wizard!==opened)return;
      if(result.saved){captureWizard();wizard.hadSecret=true;renderWizard();}
    }).catch(()=>{});
  }
  function captureWizard() {
    if (!wizard) return;
    const form = modal.querySelector('[data-wizard]');
    if (!form) return;
    for (const node of form.querySelectorAll('[data-path]')) {
      const parts = node.dataset.path.split('.');
      let ref = wizard.config;
      for (const part of parts.slice(0, -1)) {
        if (!ref[part]) ref[part] = {};
        ref = ref[part];
      }
      ref[parts.at(-1)] = node.type === 'checkbox' ? node.checked : node.type === 'number' ? Number(node.value) : node.value;
    }
    const save = form.querySelector('[data-save-secret]');
    if (save) wizard.saveSecret = save.checked;
    if (wizard.testResult && wizard.testFingerprint !== JSON.stringify(wizard.config)) wizard.testResult = null;
  }
  function wizardField(label, path, type = 'text', full = false, placeholder = '') {
    const parts = path.split('.');
    let value = wizard.config;
    for (const p of parts) value = value?.[p];
    const f = field(label, value, type, {
      'data-path': path,
      placeholder,
      autocomplete: type === 'password' ? 'new-password' : 'off'
    });
    if (full) f.node.classList.add('full');
    const help = el('small', {
      id:'field-'+path.replace('.', '-'), class:'field-error', hidden:true, 'aria-live':'polite'
    });
    f.node.append(help);
    f.input.setAttribute('aria-describedby', help.id);
    f.input.addEventListener('input', () => validateWizardField(f.input));
    if (f.input.value) validateWizardField(f.input);
    return f.node;
  }
  function validateWizardField(input) {
    const path = input.dataset.path;
    const required = ['name','database','host'].includes(path);
    const excess = M.fieldLimit(path, input.value);
    const message = excess ? excess.bytes+' / '+excess.max+' '+t('byteLimit') :
      required && !input.value.trim() ? t('requiredField') : '';
    const help = input.nextElementSibling;
    help.textContent = message;
    help.hidden = !message;
    input.setAttribute('aria-invalid', String(!!message));
    return !message;
  }
  function checkWizardFields() {
    let first;
    for (const input of modal.querySelectorAll('[data-path][aria-describedby]')) {
      if (!validateWizardField(input)) first ??= input;
    }
    if (!first) return true;
    first.focus({preventScroll:true});
    first.closest('.field-label').scrollIntoView({block:'nearest'});
    return false;
  }
  function renderWizard() {
    if (!wizard) return;
    const w = wizard,
      c = w.config;
    const body = el('div', {
      'data-wizard': true
    });
    const steps = el('nav', {
      class: 'steps',
      'aria-label': t('newConnection')
    });
    for (const [i, key] of ['engine', 'connection', 'security', 'check'].entries()) steps.append(el('div', {
      class: 'step' + (w.step === i ? ' active' : ''),
      'aria-current': w.step === i ? 'step' : false
    }, el('span', {}, i < w.step ? '✓' : i + 1), t(key)));
    if (w.step === 0) {
      body.append(el('h2', {
        style: {
          marginBottom: '16px'
        }
      }, t('engine')));
      const grid = el('div', {
        class: 'engine-grid'
      });
      for (const e of M.engines) {
        const card = button(e.name, () => {
          c.engine = e.id;
          c.port = e.port;
          c.tls.mode = e.id === 'sqlite' ? 'disable' : 'verify-full';
          w.step = 1;
          renderWizard();
        }, {
          label: e.name,
          'aria-pressed': String(c.engine === e.id),
          className: 'engine-card' + (c.engine === e.id ? ' active' : '')
        });
        card.prepend(engineLogo(e.id));
        grid.append(card);
      }
      body.append(grid);
    } else if (w.step === 1) {
      body.append(el('h2', {
        style: {
          marginBottom: '16px'
        }
      }, M.engine(c.engine).name));
      const fields = el('div', {
        class: 'fields'
      }, wizardField('name', 'name', 'text', true, c.engine === 'sqlite' ? 'Local' : 'Dev'));
      if (c.engine === 'sqlite') {
        fields.append(wizardField('sqliteFile', 'database', 'text', true));
        fields.append(button('chooseFile', () => host.postMessage({
          action: 'strata_pick_file',
          purpose: 'sqlite',
          key: 'strata.' + c.id,
          writable: c.readOnly === false
        }), {
          glyph: 'folder'
        }), el('p', {
          class: 'small'
        }, t('fileAccess')));
      } else fields.append(wizardField('host', 'host', 'text', false, 'db.example.test'), wizardField('port', 'port', 'number'), wizardField('database', 'database'), wizardField('username', 'username'), wizardField('password', 'password', 'password', true));
      const save = el('input', {
        type: 'checkbox',
        checked: w.saveSecret,
        'data-save-secret': true
      });
      fields.append(el('label', {
        class: 'check-label field-label full',
        style: {
          flexDirection: 'row'
        }
      }, save, t('savePassword')));
      const modes = el('div', {
        class: 'segmented'
      }, button('readOnly', () => {
        captureWizard();
        c.readOnly = true;
        renderWizard();
      }, {
        className: c.readOnly ? 'active' : ''
      }), button('readWrite', () => {
        captureWizard();
        c.readOnly = false;
        renderWizard();
      }, {
        className: !c.readOnly ? 'active' : ''
      }));
      fields.append(el('label', {
        class: 'field-label full'
      }, t('access'), modes), wizardField('queryTimeout', 'timeoutSeconds', 'number'));
      if (c.engine === 'oracle') fields.append(wizardField('oraclePath','oracleClientPath','text',true));
      if (c.engine === 'oracle') fields.append(button('chooseFile',()=>host.postMessage({action:'strata_pick_file',purpose:'oracle_client',key:'strata.client.'+c.id}),{glyph:'folder'}));
      if (w.hadSecret) fields.append(el('div',{class:'line full'},el('span',{class:'small muted'},t('credentialsSaved')),button('forgetCredentials',async()=>{
        captureWizard();
        try { await request('delete_secret',{id:c.id});w.hadSecret=false;w.saveSecret=false;renderWizard();notify(t('saved')); } catch(error){notify(errorText(error),true);}
      },{className:'danger secondary'})));
      body.append(fields, el('p', {
        class: 'small',
        style: {
          marginTop: '14px'
        }
      }, t('authHint')));
      if (c.engine === 'sqlserver' || c.engine === 'oracle') body.append(el('p', {class:'small',style:{marginTop:'12px'}}, t('restrictedRoleHint')));
      if (c.engine === 'oracle') body.append(el('p', {
        class: 'notice-inline',
        style: {
          marginTop: '12px'
        }
      }, t('oracleHint')));
    } else if (w.step === 2) {
      if (c.engine === 'sqlite') {
        body.append(el('p', {}, t('fileAccess')));
      } else {
        const fields = el('div', {
            class: 'fields'
          }),
          tls = el('select', {
            'data-path': 'tls.mode',
            'aria-label': t('tlsMode')
          }, el('option', {
            value: 'verify-full',
            selected: c.tls.mode !== 'disable'
          }, t('verifyFull')), el('option', {
            value: 'disable',
            selected: c.tls.mode === 'disable'
          }, t('tlsOff')));
        tls.addEventListener('change', () => {
          captureWizard();
          renderWizard();
        });
        fields.append(el('label', {
          class: 'field-label full'
        }, t('tlsMode'), tls));
        if (c.tls.mode === 'disable') fields.append(el('p', {
          class: 'notice-inline error field-label full'
        }, t('tlsWarning')));else {
          fields.append(wizardField('caCert', 'tls.caPem', 'textarea', true));
          if (c.engine !== 'sqlserver' && c.engine !== 'oracle') fields.append(wizardField('clientCert', 'tls.certificatePem', 'textarea'), wizardField('privateKey', 'tls.privateKeyPem', 'textarea'));
        }
        if (c.engine === 'sqlserver' || c.engine === 'oracle') fields.append(el('p', {class:'small field-label full'}, t(c.engine === 'sqlserver' ? 'sqlserverTlsHint' : 'oracleTlsHint')));
        const ssh = el('input', {
          type: 'checkbox',
          checked: !!c.ssh,
          onchange: e => {
            captureWizard();
            c.ssh = e.target.checked ? {
              host: '',
              port: 22,
              username: '',
              hostKey: '',
              password: '',
              privateKey: ''
            } : null;
            renderWizard();
          }
        });
        fields.append(el('label', {
          class: 'check-label field-label full',
          style: {
            flexDirection: 'row'
          }
        }, ssh, t('sshEnabled')));
        if (c.ssh) fields.append(wizardField('sshHost', 'ssh.host'), wizardField('port', 'ssh.port', 'number'), wizardField('sshUsername', 'ssh.username'), wizardField('password', 'ssh.password', 'password'), wizardField('hostKey', 'ssh.hostKey', 'text', true, 'SHA256:…'), el('p', {
          class: 'small field-label full'
        }, t('pinHint')), wizardField('privateKey', 'ssh.privateKey', 'textarea', true));
        body.append(fields);
      }
    } else {
      body.append(el('h2', {}, t(w.testResult?.ok ? 'tested' : w.testResult ? 'testFailed' : 'test')), el('p', {
        class: 'small',
        style: {
          marginTop: '10px'
        }
      }, (c.name || M.engine(c.engine).name) + ' / ' + c.database));
      if (w.testResult) {
        if (w.testResult.ok) body.append(el('div', {
          class: 'test-check'
        }, icon('check'), t('tested')), el('p', {}, t('testHint')));else body.append(el('div', {
          class: 'notice-inline error',
          style: {
            marginTop: '15px'
          }
        }, errorText(w.testResult.error)));
      } else body.append(el('p', {
        style: {
          marginTop: '16px'
        }
      }, t('testHint')));
      body.append(button(w.testResult ? 'retry' : 'test', testWizard, {
        glyph: 'refresh',
        className: 'secondary',
        disabled: S.busy,
        style: {
          marginTop: '16px'
        }
      }));
    }
    if (w.restartRequired) body.append(el('div', {
      class: 'notice-inline',
      style: {
        marginTop: '16px'
      }
    }, t('restartNeeded'), el('p', {
      class: 'small'
    }, t('restartHint'))));
    const actions = [];
    if (w.step > 0) actions.push(button('back', () => {
      captureWizard();
      w.step--;
      renderWizard();
    }, {
      disabled: S.busy
    }));
    if (w.sourceId) actions.push(button('remove', async () => {
      if (!(await confirmDialog(t('remove'), t('deleteConnectionHint'), true))) return;
      try {
        await request('remove_connection', {
          id: w.sourceId
        });
        S.connections = S.connections.filter(x => x.id !== w.sourceId);
        closeModal();
        render();
      } catch (e) {
        notify(errorText(e), true);
      }
    }, {
      className: 'danger',
      disabled: S.busy
    }));
    actions.push(el('span', {
      class: 'spacer'
    }));
    if (w.step < 3) actions.push(button('next', () => {
      captureWizard();
      if (!checkWizardFields()) return;
      w.step++;
      renderWizard();
    }, {
      className: 'primary',
      disabled: S.busy
    }));else {
      actions.push(button('saveOnly', () => saveWizard(false), {
        disabled: S.busy
      }), button(w.restartRequired ? 'reopen' : 'saveConnect', () => saveWizard(!w.restartRequired, w.restartRequired), {
        className: 'primary',
        disabled: S.busy
      }));
    }
    openModal(t('newConnection'), body, actions);
    modal.querySelector('.modal-heading').after(steps);
  }
  async function testWizard() {
    captureWizard();
    const w = wizard;
    if (!w) return;
    const b = modal.querySelector('.modal-body');
    b?.setAttribute('aria-busy', 'true');
    try {
      const result = await run('test_connection', {
        config: w.config
      }, {
        silent: true
      });
      w.testFingerprint = JSON.stringify(w.config);
      w.testResult = {
        ok: true,
        result
      };
    } catch (error) {
      w.testResult = {
        ok: false,
        error
      };
    } finally {
      if (wizard === w) {
        w.step = 3;
        renderWizard();
      }
    }
  }
  async function saveWizard(andConnect, restart = false) {
    captureWizard();
    const w = wizard;
    if (!w) return;
    try {
      if (!w.config.id) w.config.id = 'db-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 7);
      const saved = await request('save_connection', {
        config: w.config
      });
      const clean = M.config(saved.connection || w.config);
      const index = S.connections.findIndex(c => c.id === clean.id);
      if (index < 0) S.connections.push(clean);else S.connections[index] = clean;
      if (w.saveSecret) await request('save_secret', {
        id: clean.id,
        secret: Object.fromEntries(Object.entries({
          password: w.config.password || '',
          tlsPrivateKey: w.config.tls.privateKeyPem || '',
          sshPassword: w.config.ssh?.password || '',
          sshPrivateKey: w.config.ssh?.privateKey || ''
        }).filter(([,value])=>value!==''))
      });
      if (restart) {
        if (S.connected) await disconnect();
        if (S.connected || S.busy) return;
        const state = persistNow();
        await request('prepare_restart', {
          state
        });
        host.postMessage({
          action: 'strata_restart'
        });
        closeModal();
        return;
      }
      const transient = w.config;
      closeModal();
      persistNow();
      render();
      notify(t('saved'));
      if (andConnect) await connect(transient);
    } catch (error) {
      notify(errorText(error), true);
    }
  }
  window.addEventListener('message', ({
    data
  }) => {
    if (!data || typeof data !== 'object') return;
    if (data.kind === 'response') {
      const item = pending.get(data.id);
      if (item) {
        pending.delete(data.id);
        clearTimeout(item.timeout);
        data.ok ? item.resolve(data.result) : item.reject(data.error || 'error');
      }
      return;
    }
    if (data.kind === 'state') {
      const value = M.persistent(data.state);
      S.locale = data.locale === 'ru' ? 'ru' : 'en';
      document.documentElement.lang = S.locale;
      S.connections = value.connections;
      S.drafts = value.drafts;
      S.history = M.array(data.state?.history);
      sql = S.drafts.scratch || '';
      render();
      publishNavigator();
      if (window.jdeLinks && !linksReady) {
        linksReady = true;
        window.jdeLinks.bind(host, receiveLink, 1);
      }
    } else if (data.kind === 'session') {
      const status = M.object(data.status), changed = S.connected !== !!status.connected;
      S.connected = !!status.connected;
      if (status.connection) S.connection = M.config(status.connection);
      if (status.transaction) S.transaction = status.transaction;
      if (!S.connected) { S.schema = []; if (S.transaction.state !== 'unknown') clearResult(); }
      renderTransaction();
      renderNavigator();
      if (changed) render();
      updateButtons();
    } else if (data.kind === 'credential_warning') {
      notify(errorText(data.error));
    } else if (data.kind === 'error') {
      notify(errorText(data.error),true);
    } else if (data.kind === 'progress') {
      S.busy = !!data.active;
      S.operation = data.operation || '';
      renderOperation();
      updateButtons();
    } else if (data.kind === 'file_selected') {
      if (wizard) {
        captureWizard();
        if (data.purpose === 'sqlite') wizard.config.database = data.path;
        if (data.purpose === 'oracle_client') wizard.config.oracleClientPath = data.path;
        wizard.restartRequired = !!data.restartRequired;
        renderWizard();
      }
    } else if (data.kind === 'navigate') {
      const c = currentConnection(data.connectionId);
      const after = async () => {
        if (data.table) await selectTable({
          schema: data.schema,
          name: data.table
        });
        if (data.view) await switchView(data.view);
      };
      if (c && S.connection?.id !== c.id) connect(c).then(after).catch(() => {});else after().catch(() => {});
    } else if (data.kind === 'navigator_mode') {
      S.navigatorMode = !!data.native;
      root.classList.toggle('native-navigator', S.navigatorMode);
    }
  });
  document.addEventListener('keydown', async event => {
    if (modal.open) return;
    if ((event.metaKey || event.ctrlKey) && event.key === 's') {
      event.preventDefault();
      try { await request('save_state',{state:persistNow()});notify(t('saved')); } catch(error){notify(errorText(error),true);}
    }
    if (event.key === 'Escape' && S.busy) {
      request('cancel').catch(() => {});
    }
  });
  window.addEventListener('beforeunload', persistNow);
  host.postMessage({
    action: 'ready'
  });
})();
