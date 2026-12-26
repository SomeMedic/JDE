//! Engine-specific catalog SQL stays separate from presentation and user values.
use crate::driver::{Driver, QueryResult};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

pub fn identifier(engine: &str, name: &str) -> Result<String, String> {
    if name.is_empty() || name.len() > 1024 || name.contains('\0') {
        return Err("invalid_identifier".into());
    }
    Ok(match engine {
        "mysql" | "mariadb" => format!("`{}`", name.replace('`', "``")),
        "sqlserver" => format!("[{}]", name.replace(']', "]]")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    })
}
pub fn qualified(engine: &str, schema: &str, table: &str) -> Result<String, String> {
    Ok(format!(
        "{}.{}",
        identifier(engine, schema)?,
        identifier(engine, table)?
    ))
}
pub fn placeholder(engine: &str, index: usize) -> String {
    match engine {
        "postgres" => format!("${index}"),
        "sqlserver" => format!("@P{index}"),
        "oracle" => format!(":{index}"),
        _ => "?".into(),
    }
}

pub fn records(result: &QueryResult) -> Vec<Value> {
    result
        .rows
        .iter()
        .map(|row| {
            Value::Object(
                result
                    .columns
                    .iter()
                    .zip(row)
                    .map(|(c, v)| (c.name.to_ascii_lowercase(), v.clone()))
                    .collect(),
            )
        })
        .collect()
}
pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn truth(value: &Value) -> bool {
    value == true
        || value == 1
        || matches!(value.as_str(), Some("1" | "YES" | "yes" | "t" | "true"))
}
fn run(
    driver: &mut dyn Driver,
    sql: &str,
    params: &[Value],
    cancel: &AtomicBool,
) -> Result<Vec<Value>, String> {
    let result = driver.query(sql, params, 1000, cancel)?;
    if result.truncated {
        return Err("catalog_limit_exceeded".into());
    }
    Ok(records(&result))
}

pub fn schema(driver: &mut dyn Driver, engine: &str, cancel: &AtomicBool) -> Result<Value, String> {
    let sql = match engine {
        "sqlite" => {
            "SELECT 'main' AS schema, name, type AS kind FROM sqlite_schema WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name"
        }
        "postgres" => {
            "SELECT table_schema AS schema, table_name AS name, table_type AS kind FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog','information_schema') ORDER BY table_schema,table_name"
        }
        "mysql" | "mariadb" => {
            "SELECT table_schema AS `schema`, table_name AS name, table_type AS kind FROM information_schema.tables WHERE table_schema=DATABASE() ORDER BY table_name"
        }
        "sqlserver" => {
            "SELECT TABLE_SCHEMA AS [schema],TABLE_NAME AS name,TABLE_TYPE AS kind FROM INFORMATION_SCHEMA.TABLES ORDER BY TABLE_SCHEMA,TABLE_NAME"
        }
        "oracle" => {
            "SELECT owner AS schema,table_name AS name,'TABLE' AS kind FROM all_tables WHERE owner=SYS_CONTEXT('USERENV','CURRENT_SCHEMA') UNION ALL SELECT owner,view_name,'VIEW' FROM all_views WHERE owner=SYS_CONTEXT('USERENV','CURRENT_SCHEMA') ORDER BY 1,2"
        }
        _ => return Err("unsupported_engine".into()),
    };
    let tables = run(driver, sql, &[], cancel)?;
    let mut schemas = Vec::<String>::new();
    for row in &tables {
        let s = text(row, "schema");
        if !schemas.iter().any(|known| known == s) {
            schemas.push(s.into());
        }
    }
    Ok(json!({"tables":tables,"schemas":schemas}))
}

pub fn structure(
    driver: &mut dyn Driver,
    engine: &str,
    schema: &str,
    table: &str,
    cancel: &AtomicBool,
) -> Result<Value, String> {
    identifier(engine, schema)?;
    identifier(engine, table)?;
    let (columns, indexes, foreign_keys, triggers) = match engine {
        "sqlite" => {
            if schema != "main" {
                return Err("invalid_schema".into());
            }
            let rows = run(
                driver,
                "SELECT name,type,\"notnull\",dflt_value,pk,hidden FROM pragma_table_xinfo(?)",
                &[json!(table)],
                cancel,
            )?;
            let columns=rows.into_iter().map(|r|json!({"name":r["name"],"dataType":r["type"],"nullable":!truth(&r["notnull"])&&!truth(&r["pk"]),"default":r["dflt_value"],"primaryKey":r["pk"].as_i64().is_some_and(|n|n>0),"generated":r["hidden"]!=0})).collect::<Vec<_>>();
            let index_rows = run(
                driver,
                "SELECT i.name,i.\"unique\",i.origin,i.partial,x.name AS column_name,x.\"desc\" AS descending,x.coll AS collation,x.cid FROM pragma_index_list(?) i LEFT JOIN pragma_index_xinfo(i.name) x ON x.\"key\"=1 ORDER BY i.name,x.seqno",
                &[json!(table)],
                cancel,
            )?;
            let mut indexes = Vec::<Value>::new();
            for row in index_rows {
                let column = json!({"name":row["column_name"],"descending":truth(&row["descending"]),"collation":row["collation"],"expression":row["cid"] == -2});
                if let Some(index) = indexes.iter_mut().find(|i| i["name"] == row["name"]) {
                    index["columns"].as_array_mut().unwrap().push(column);
                } else {
                    indexes.push(json!({"name":row["name"],"unique":truth(&row["unique"]),"primary":row["origin"] == "pk","partial":truth(&row["partial"]),"columns":[column]}));
                }
            }
            let fks = run(
                driver,
                "SELECT id,seq,\"table\",\"from\",\"to\",on_update,on_delete FROM pragma_foreign_key_list(?) ORDER BY id,seq",
                &[json!(table)],
                cancel,
            )?;
            let mut keys = Vec::<Value>::new();
            for f in fks {
                let name = format!("fk_{}_{}", table, f["id"]);
                if let Some(k) = keys.iter_mut().find(|k| k["name"] == name) {
                    k["columns"].as_array_mut().unwrap().push(f["from"].clone());
                    k["referencedColumns"]
                        .as_array_mut()
                        .unwrap()
                        .push(f["to"].clone());
                } else {
                    keys.push(json!({"name":name,"schema":schema,"table":table,"columns":[f["from"]],"referencedSchema":schema,"referencedTable":f["table"],"referencedColumns":[f["to"]],"onDelete":f["on_delete"],"onUpdate":f["on_update"]}));
                }
            }
            // An omitted REFERENCES column list means the ordered parent primary key.
            // Resolve it from the real catalog rather than drawing an endpoint at NULL.
            for key in &mut keys {
                if key["referencedColumns"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(Value::is_null)
                {
                    let parent = text(key, "referencedTable");
                    let rows = run(
                        driver,
                        "SELECT name FROM pragma_table_xinfo(?) WHERE pk>0 ORDER BY pk",
                        &[json!(parent)],
                        cancel,
                    )?;
                    let names = rows
                        .into_iter()
                        .map(|r| r["name"].clone())
                        .collect::<Vec<_>>();
                    if names.len() == key["columns"].as_array().unwrap().len() {
                        key["referencedColumns"] = json!(names);
                    }
                }
            }
            let triggers = run(
                driver,
                "SELECT name,sql FROM sqlite_schema WHERE type='trigger' AND tbl_name=? ORDER BY name",
                &[json!(table)],
                cancel,
            )?;
            (columns, indexes, keys, triggers)
        }
        "postgres" => {
            let p = [json!(schema), json!(table)];
            let rows = run(
                driver,
                "SELECT c.column_name AS name,c.data_type AS type,c.is_nullable,c.column_default,c.is_generated,EXISTS(SELECT 1 FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage k ON k.constraint_catalog=tc.constraint_catalog AND k.constraint_schema=tc.constraint_schema AND k.constraint_name=tc.constraint_name AND k.table_name=tc.table_name WHERE tc.constraint_type='PRIMARY KEY' AND k.table_schema=c.table_schema AND k.table_name=c.table_name AND k.column_name=c.column_name) AS pk FROM information_schema.columns c WHERE c.table_schema=$1 AND c.table_name=$2 ORDER BY c.ordinal_position",
                &p,
                cancel,
            )?;
            let columns = rows.into_iter().map(normalize_column).collect();
            let indexes = run(
                driver,
                "SELECT indexname AS name,indexdef AS definition FROM pg_indexes WHERE schemaname=$1 AND tablename=$2 ORDER BY indexname",
                &p,
                cancel,
            )?;
            let fks = run(
                driver,
                "SELECT tc.constraint_name AS name,kcu.column_name AS column_name,ccu.table_schema AS referenced_schema,ccu.table_name AS referenced_table,ccu.column_name AS referenced_column,rc.update_rule,rc.delete_rule FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage kcu ON tc.constraint_catalog=kcu.constraint_catalog AND tc.constraint_schema=kcu.constraint_schema AND tc.constraint_name=kcu.constraint_name JOIN information_schema.referential_constraints rc ON rc.constraint_catalog=tc.constraint_catalog AND rc.constraint_schema=tc.constraint_schema AND rc.constraint_name=tc.constraint_name JOIN information_schema.key_column_usage ccu ON ccu.constraint_catalog=rc.unique_constraint_catalog AND ccu.constraint_schema=rc.unique_constraint_schema AND ccu.constraint_name=rc.unique_constraint_name AND ccu.ordinal_position=kcu.position_in_unique_constraint WHERE tc.constraint_type='FOREIGN KEY' AND tc.table_schema=$1 AND tc.table_name=$2 ORDER BY tc.constraint_name,kcu.ordinal_position",
                &p,
                cancel,
            )?;
            let triggers = run(
                driver,
                "SELECT trigger_name AS name,event_manipulation AS event,action_statement AS definition FROM information_schema.triggers WHERE event_object_schema=$1 AND event_object_table=$2 ORDER BY trigger_name",
                &p,
                cancel,
            )?;
            (
                columns,
                indexes,
                group_foreign_keys(fks, schema, table),
                triggers,
            )
        }
        "mysql" | "mariadb" => {
            let p = [json!(schema), json!(table)];
            let rows = run(
                driver,
                "SELECT column_name AS name,column_type AS type,is_nullable,column_default,column_key AS pk,extra AS is_generated FROM information_schema.columns WHERE table_schema=? AND table_name=? ORDER BY ordinal_position",
                &p,
                cancel,
            )?;
            let columns = rows
                .into_iter()
                .map(|mut r| {
                    r["pk"] = json!(r["pk"] == "PRI");
                    let generated = text(&r, "is_generated").contains("GENERATED");
                    r["is_generated"] = json!(if generated { "ALWAYS" } else { "NEVER" });
                    normalize_column(r)
                })
                .collect();
            let indexes = run(
                driver,
                "SELECT index_name AS name,column_name,non_unique,seq_in_index FROM information_schema.statistics WHERE table_schema=? AND table_name=? ORDER BY index_name,seq_in_index",
                &p,
                cancel,
            )?;
            let fks = run(
                driver,
                "SELECT k.constraint_name AS name,k.column_name,k.referenced_table_schema AS referenced_schema,k.referenced_table_name AS referenced_table,k.referenced_column_name AS referenced_column,r.update_rule,r.delete_rule FROM information_schema.key_column_usage k JOIN information_schema.referential_constraints r ON r.constraint_schema=k.constraint_schema AND r.constraint_name=k.constraint_name AND r.table_name=k.table_name WHERE k.table_schema=? AND k.table_name=? AND k.referenced_table_name IS NOT NULL ORDER BY k.constraint_name,k.ordinal_position",
                &p,
                cancel,
            )?;
            let triggers = run(
                driver,
                "SELECT trigger_name AS name,event_manipulation AS event,action_statement AS definition FROM information_schema.triggers WHERE event_object_schema=? AND event_object_table=? ORDER BY trigger_name",
                &p,
                cancel,
            )?;
            (
                columns,
                indexes,
                group_foreign_keys(fks, schema, table),
                triggers,
            )
        }
        "sqlserver" => {
            let p = [json!(schema), json!(table)];
            let rows = run(
                driver,
                "SELECT c.name,ty.name AS type,c.is_nullable,dc.definition AS column_default,c.is_computed AS is_generated,CASE WHEN EXISTS(SELECT 1 FROM sys.index_columns ic JOIN sys.indexes i ON i.object_id=ic.object_id AND i.index_id=ic.index_id WHERE i.is_primary_key=1 AND ic.object_id=c.object_id AND ic.column_id=c.column_id) THEN 1 ELSE 0 END AS pk FROM sys.columns c JOIN sys.types ty ON c.user_type_id=ty.user_type_id JOIN sys.tables t ON c.object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id LEFT JOIN sys.default_constraints dc ON c.default_object_id=dc.object_id WHERE s.name=@P1 AND t.name=@P2 ORDER BY c.column_id",
                &p,
                cancel,
            )?;
            let columns = rows.into_iter().map(normalize_column).collect();
            let indexes = run(
                driver,
                "SELECT i.name,i.is_unique,i.is_primary_key FROM sys.indexes i JOIN sys.tables t ON i.object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id WHERE s.name=@P1 AND t.name=@P2 AND i.name IS NOT NULL",
                &p,
                cancel,
            )?;
            let fks = run(
                driver,
                "SELECT f.name,c.name AS column_name,rs.name AS referenced_schema,rt.name AS referenced_table,rc.name AS referenced_column,f.update_referential_action_desc AS update_rule,f.delete_referential_action_desc AS delete_rule FROM sys.foreign_keys f JOIN sys.foreign_key_columns fc ON f.object_id=fc.constraint_object_id JOIN sys.tables t ON fc.parent_object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id JOIN sys.columns c ON c.object_id=t.object_id AND c.column_id=fc.parent_column_id JOIN sys.tables rt ON fc.referenced_object_id=rt.object_id JOIN sys.schemas rs ON rt.schema_id=rs.schema_id JOIN sys.columns rc ON rc.object_id=rt.object_id AND rc.column_id=fc.referenced_column_id WHERE s.name=@P1 AND t.name=@P2 ORDER BY f.name,fc.constraint_column_id",
                &p,
                cancel,
            )?;
            let triggers = run(
                driver,
                "SELECT tr.name,OBJECT_DEFINITION(tr.object_id) AS definition FROM sys.triggers tr JOIN sys.tables t ON tr.parent_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id WHERE s.name=@P1 AND t.name=@P2",
                &p,
                cancel,
            )?;
            (
                columns,
                indexes,
                group_foreign_keys(fks, schema, table),
                triggers,
            )
        }
        "oracle" => {
            let p = [json!(schema), json!(table)];
            let rows = run(
                driver,
                "SELECT c.column_name AS name,c.data_type AS type,c.nullable AS is_nullable,c.data_default AS column_default,c.virtual_column AS is_generated,CASE WHEN EXISTS(SELECT 1 FROM all_cons_columns k JOIN all_constraints t ON t.owner=k.owner AND t.constraint_name=k.constraint_name WHERE t.constraint_type='P' AND k.owner=c.owner AND k.table_name=c.table_name AND k.column_name=c.column_name) THEN 1 ELSE 0 END AS pk FROM all_tab_cols c WHERE c.owner=:1 AND c.table_name=:2 ORDER BY c.column_id",
                &p,
                cancel,
            )?;
            let columns = rows
                .into_iter()
                .map(|mut r| {
                    r["is_nullable"] = json!(r["is_nullable"] == "Y");
                    normalize_column(r)
                })
                .collect();
            let indexes = run(
                driver,
                "SELECT index_name AS name,uniqueness,status FROM all_indexes WHERE table_owner=:1 AND table_name=:2",
                &p,
                cancel,
            )?;
            let fks = run(
                driver,
                "SELECT c.constraint_name AS name,k.column_name,r.owner AS referenced_schema,r.table_name AS referenced_table,rk.column_name AS referenced_column,c.delete_rule,'NO ACTION' AS update_rule FROM all_constraints c JOIN all_cons_columns k ON k.owner=c.owner AND k.constraint_name=c.constraint_name JOIN all_constraints r ON r.owner=c.r_owner AND r.constraint_name=c.r_constraint_name JOIN all_cons_columns rk ON rk.owner=r.owner AND rk.constraint_name=r.constraint_name AND rk.position=k.position WHERE c.constraint_type='R' AND c.owner=:1 AND c.table_name=:2 ORDER BY c.constraint_name,k.position",
                &p,
                cancel,
            )?;
            let triggers = run(
                driver,
                "SELECT trigger_name AS name,triggering_event AS event,status FROM all_triggers WHERE table_owner=:1 AND table_name=:2",
                &p,
                cancel,
            )?;
            (
                columns,
                indexes,
                group_foreign_keys(fks, schema, table),
                triggers,
            )
        }
        _ => return Err("unsupported_engine".into()),
    };
    let primary_key = columns
        .iter()
        .filter(|c| c["primaryKey"] == true)
        .map(|c| c["name"].clone())
        .collect::<Vec<_>>();
    let constraints = constraints(driver, engine, schema, table, cancel)?;
    let mut safety = transaction_safety(driver, engine, schema, table, cancel)?;
    if matches!(engine, "mysql" | "mariadb") && !triggers.is_empty() {
        // The network write gate cannot prove the storage used by trigger bodies.
        // Reflect its refusal before the user prepares an unapplicable grid batch.
        safety["writeSafety"] = json!("unknown");
    }
    Ok(
        json!({"schema":schema,"table":table,"columns":columns,"indexes":indexes,"foreignKeys":foreign_keys,"constraints":constraints,"triggers":triggers,"primaryKey":primary_key,"editable":!primary_key.is_empty() && safety["writeSafety"]=="transactional","storageEngine":safety["storageEngine"],"transactional":safety["transactional"],"writeSafety":safety["writeSafety"]}),
    )
}

/// A primary key is not enough for safely reviewed writes: nontransactional
/// MySQL storage engines can retain earlier batch writes after ROLLBACK.
pub(crate) fn transaction_safety(
    driver: &mut dyn Driver,
    engine: &str,
    schema: &str,
    table: &str,
    cancel: &AtomicBool,
) -> Result<Value, String> {
    if !matches!(engine, "mysql" | "mariadb") {
        return Ok(
            json!({"storageEngine":engine,"transactional":true,"writeSafety":"transactional"}),
        );
    }
    let rows = run(
        driver,
        "SELECT t.ENGINE AS engine,e.TRANSACTIONS AS transactions FROM information_schema.TABLES t LEFT JOIN information_schema.ENGINES e ON UPPER(e.ENGINE)=UPPER(t.ENGINE) WHERE t.TABLE_SCHEMA=? AND t.TABLE_NAME=?",
        &[json!(schema), json!(table)],
        cancel,
    )?;
    let row = rows.first();
    let engine = row.and_then(|r| r["engine"].as_str());
    let transactions = row.and_then(|r| r["transactions"].as_str());
    let transactional = transactions.is_some_and(|v| v.eq_ignore_ascii_case("YES"));
    let status = if transactional {
        "transactional"
    } else if transactions.is_some_and(|v| v.eq_ignore_ascii_case("NO")) {
        "non-transactional"
    } else {
        "unknown"
    };
    Ok(json!({"storageEngine":engine,"transactional":transactional,"writeSafety":status}))
}

fn constraints(
    driver: &mut dyn Driver,
    engine: &str,
    schema: &str,
    table: &str,
    cancel: &AtomicBool,
) -> Result<Vec<Value>, String> {
    let params = [json!(schema), json!(table)];
    let sql = match engine {
        "sqlite" => {
            let rows = run(
                driver,
                "SELECT sql AS definition FROM sqlite_schema WHERE name=? AND type='table'",
                &[json!(table)],
                cancel,
            )?;
            let Some(sql) = rows.first().and_then(|r| r["definition"].as_str()) else {
                return Ok(Vec::new());
            };
            return Ok(sqlite_constraints(sql));
        }
        "postgres" => {
            "SELECT t.constraint_name AS name,t.constraint_type AS kind,c.check_clause AS definition FROM information_schema.table_constraints t LEFT JOIN information_schema.check_constraints c ON c.constraint_catalog=t.constraint_catalog AND c.constraint_schema=t.constraint_schema AND c.constraint_name=t.constraint_name WHERE t.table_schema=$1 AND t.table_name=$2 ORDER BY t.constraint_name"
        }
        "mysql" | "mariadb" => {
            "SELECT t.constraint_name AS name,t.constraint_type AS kind,c.check_clause AS definition FROM information_schema.table_constraints t LEFT JOIN information_schema.check_constraints c ON c.constraint_schema=t.constraint_schema AND c.constraint_name=t.constraint_name WHERE t.table_schema=? AND t.table_name=? ORDER BY t.constraint_name"
        }
        "sqlserver" => {
            "SELECT c.name,'CHECK' AS kind,c.definition FROM sys.check_constraints c JOIN sys.objects t ON c.parent_object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id WHERE s.name=@P1 AND t.name=@P2 UNION ALL SELECT c.name,CASE WHEN c.type='PK' THEN 'PRIMARY KEY' ELSE 'UNIQUE' END,NULL FROM sys.key_constraints c JOIN sys.objects t ON c.parent_object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id WHERE s.name=@P1 AND t.name=@P2 UNION ALL SELECT c.name,'FOREIGN KEY',NULL FROM sys.foreign_keys c JOIN sys.objects t ON c.parent_object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id WHERE s.name=@P1 AND t.name=@P2 UNION ALL SELECT c.name,'DEFAULT',c.definition FROM sys.default_constraints c JOIN sys.objects t ON c.parent_object_id=t.object_id JOIN sys.schemas s ON t.schema_id=s.schema_id WHERE s.name=@P1 AND t.name=@P2"
        }
        "oracle" => {
            "SELECT constraint_name AS name,CASE constraint_type WHEN 'P' THEN 'PRIMARY KEY' WHEN 'U' THEN 'UNIQUE' WHEN 'R' THEN 'FOREIGN KEY' WHEN 'C' THEN 'CHECK' ELSE constraint_type END AS kind,search_condition_vc AS definition,status FROM all_constraints WHERE owner=:1 AND table_name=:2 ORDER BY constraint_name"
        }
        _ => return Err("unsupported_engine".into()),
    };
    run(driver, sql, &params, cancel)
}

fn sqlite_constraints(sql: &str) -> Vec<Value> {
    use sqlparser::ast::{ColumnOption, Statement, TableConstraint};
    let Ok(statements) =
        sqlparser::parser::Parser::parse_sql(&sqlparser::dialect::SQLiteDialect {}, sql)
    else {
        // Preserve the actual definition for syntax newer than the parser instead of inventing metadata.
        return vec![json!({"name":null,"kind":"TABLE DEFINITION","definition":sql})];
    };
    let Some(Statement::CreateTable(table)) = statements.into_iter().next() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for constraint in table.constraints {
        let (kind, name) = match &constraint {
            TableConstraint::PrimaryKey(c) => ("PRIMARY KEY", &c.name),
            TableConstraint::Unique(c) => ("UNIQUE", &c.name),
            TableConstraint::ForeignKey(c) => ("FOREIGN KEY", &c.name),
            TableConstraint::Check(c) => ("CHECK", &c.name),
            _ => continue,
        };
        result.push(json!({"name":name.as_ref().map(|n|n.value.as_str()),"kind":kind,"definition":constraint.to_string()}));
    }
    for column in table.columns {
        for option in column.options {
            let kind = match &option.option {
                ColumnOption::PrimaryKey(_) => "PRIMARY KEY",
                ColumnOption::Unique(_) => "UNIQUE",
                ColumnOption::ForeignKey(_) => "FOREIGN KEY",
                ColumnOption::Check(_) => "CHECK",
                ColumnOption::NotNull => "NOT NULL",
                _ => continue,
            };
            result.push(json!({"name":option.name.as_ref().map(|n|n.value.as_str()),"kind":kind,"column":column.name.value,"definition":option.option.to_string()}));
        }
    }
    result
}

fn normalize_column(row: Value) -> Value {
    json!({"name":row["name"],"dataType":row["type"],"nullable":truth(&row["is_nullable"]),"default":row["column_default"],"primaryKey":truth(&row["pk"]),"generated":matches!(row["is_generated"].as_str(),Some("ALWAYS"|"YES"))||row["is_generated"]==true||row["is_generated"]==1})
}
fn group_foreign_keys(rows: Vec<Value>, schema: &str, table: &str) -> Vec<Value> {
    let mut keys = Vec::<Value>::new();
    for row in rows {
        if let Some(k) = keys.iter_mut().find(|k| k["name"] == row["name"]) {
            k["columns"]
                .as_array_mut()
                .unwrap()
                .push(row["column_name"].clone());
            k["referencedColumns"]
                .as_array_mut()
                .unwrap()
                .push(row["referenced_column"].clone());
        } else {
            keys.push(json!({"name":row["name"],"schema":schema,"table":table,"columns":[row["column_name"]],"referencedSchema":row["referenced_schema"],"referencedTable":row["referenced_table"],"referencedColumns":[row["referenced_column"]],"onDelete":row["delete_rule"],"onUpdate":row["update_rule"]}));
        }
    }
    keys
}
