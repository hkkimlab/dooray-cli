use super::*;
impl Client {
    pub async fn stream(&self, a: &Args) -> Result<(V, String)> {
        let size = a.number("size", 20)?;
        if size > 200 {
            return Err(usage("--size must be 1..200"));
        }
        let mut cursor = a.s("before").to_owned();
        let mut all = vec![];
        let mut seen = std::collections::HashSet::new();
        loop {
            let e=self.envelope("GET","/common/v1/streams",json!({"size":size,"before":(!cursor.is_empty()).then_some(&cursor),"read":a.has("unread").then_some(false)}),V::Null).await?;
            if array(&e["result"]).is_empty() {
                cursor.clear();
                break;
            }
            all.extend_from_slice(array(&e["result"]));
            cursor = cell(&e["cursor"]);
            if !a.has("all") || cursor.is_empty() || !seen.insert(cursor.clone()) {
                break;
            }
        }
        Ok((V::Array(all), cursor))
    }
    pub async fn common(&self, a: &Args) -> Result<V> {
        let x = a.arg(0);
        match a.name.as_str() {
            "member get" => {
                self.get(
                    &format!("/common/v1/members/{}", self.member(x).await?),
                    V::Null,
                )
                .await
            }
            "member list" => {
                let q = defined(
                    json!({"name":a.opt("search"),"userCode":a.opt("user-code"),"externalEmailAddresses":a.opt("email")}),
                );
                if q == json!({}) {
                    return Err(usage("member list needs --search, --user-code or --email"));
                }
                Ok(V::Array(
                    self.list("/common/v1/members", q, a.limit()).await?,
                ))
            }
            "contact list" => Ok(V::Array(
                self.list("/contacts/v1/contacts", V::Null, a.limit())
                    .await?,
            )),
            "contact get" => {
                self.get(&format!("/contacts/v1/contacts/{x}"), V::Null)
                    .await
            }
            "contact search" => {
                let mut v = self
                    .write(
                        "POST",
                        "/contacts/v1/contacts/search",
                        json!({"all":a.values}),
                    )
                    .await?;
                if a.limit() > 0
                    && let Some(rows) = v.as_array_mut()
                {
                    rows.truncate(a.limit())
                }
                Ok(v)
            }
            "incoming-hook create" => {
                let service = a.choice(
                    "service",
                    "incoming|github|jenkins|trello|newrelic|jira|bitbucket|ifttt",
                )?;
                let mut ids = vec![];
                for p in a.many("project") {
                    ids.push(self.project_id(p).await?)
                }
                self.write(
                    "POST",
                    "/common/v1/incoming-hooks",
                    json!({"name":a.s("name"),"serviceType":service,"projectIds":ids}),
                )
                .await
            }
            "incoming-hook get" | "incoming-hook delete" => {
                self.write(
                    if a.name.ends_with("get") {
                        "GET"
                    } else {
                        "DELETE"
                    },
                    &format!("/common/v1/incoming-hooks/{x}"),
                    V::Null,
                )
                .await
            }
            _ => Err(usage("unknown operation")),
        }
    }
}
