// src/repositories/composition_repository.rs

use crate::dto::ComponentInputDto;
use crate::models::ArticleComposition;
use sqlx::{Error, MySql, MySqlConnection, MySqlPool, QueryBuilder};

pub struct SqlxCompositionRepository {
    pool: MySqlPool,
}

impl SqlxCompositionRepository {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }

    pub async fn find_compositions_by_bundle_ids(
        &self,
        ids: &[u64],
    ) -> Result<Vec<ArticleComposition>, Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut builder: QueryBuilder<MySql> = QueryBuilder::new(
            "SELECT id, bundle_id, component_id, quantity FROM article_composition WHERE bundle_id IN (",
        );
        let mut sep = builder.separated(", ");
        for id in ids {
            sep.push_bind(*id);
        }
        sep.push_unseparated(")");

        builder
            .build_query_as::<ArticleComposition>()
            .fetch_all(&self.pool)
            .await
    }

    pub async fn find_by_bundle_ids(&self, ids: &[u64]) -> Result<Vec<ArticleComposition>, Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut builder: QueryBuilder<MySql> = QueryBuilder::new(
            "SELECT id, bundle_id, component_id, quantity FROM article_composition WHERE bundle_id IN ("
        );
        let mut sep = builder.separated(", ");
        for id in ids {
            sep.push_bind(*id);
        }
        sep.push_unseparated(")");

        builder
            .build_query_as::<ArticleComposition>()
            .fetch_all(&self.pool)
            .await
    }

    pub async fn find_affected_bundles(&self, stock_id: u64) -> Result<Vec<u64>, Error> {
        // 🧠 FIKSIRANO: Tip promenjen u Vec<u64> i upit prilagođen da vraća direktno ID-jeve
        // od kojih ovaj bundle zavisi, kako bi tvoj modal na frontendu radio savršeno!
        sqlx::query_scalar::<_, u64>(
            "SELECT component_id FROM article_composition WHERE bundle_id = ?",
        )
        .bind(stock_id)
        .fetch_all(&self.pool)
        .await
    }

    /// Imena paketa u kojima je dati artikal komponenta
    pub async fn find_bundle_names_using(
        &self,
        component_id: u64,
        conn: &mut MySqlConnection,
    ) -> Result<Vec<String>, Error> {
        sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT a.name FROM article_composition ac \
             JOIN article a ON a.id = ac.bundle_id \
             WHERE ac.component_id = ? ORDER BY a.name",
        )
        .bind(component_id)
        .fetch_all(conn)
        .await
    }

    /// Da li je artikal paket (ima bar jednu komponentu)
    pub async fn is_bundle(
        &self,
        article_id: u64,
        conn: &mut MySqlConnection,
    ) -> Result<bool, Error> {
        let count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(1) FROM article_composition WHERE bundle_id = ?",
        )
        .bind(article_id)
        .fetch_one(conn)
        .await?;
        Ok(count > 0)
    }

    pub async fn save_compositions(
        &self,
        bundle_id: u64,
        comps: &[ComponentInputDto],
        conn: &mut MySqlConnection, // 🧠 Koristimo čistu konekciju umesto tx
    ) -> Result<(), Error> {
        if comps.is_empty() {
            return Ok(());
        }
        let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
            "INSERT INTO article_composition (bundle_id, component_id, quantity) ",
        );
        qb.push_values(comps, |mut b, comp| {
            b.push_bind(bundle_id)
                .push_bind(comp.component_id)
                .push_bind(comp.quantity);
        });
        qb.build().execute(conn).await?;
        Ok(())
    }

    pub async fn delete_compositions(
        &self,
        bundle_id: u64,
        conn: &mut MySqlConnection, // 🧠 Koristimo čistu konekciju umesto tx
    ) -> Result<(), Error> {
        sqlx::query("DELETE FROM article_composition WHERE bundle_id = ?")
            .bind(bundle_id)
            .execute(conn)
            .await?;
        Ok(())
    }
}
