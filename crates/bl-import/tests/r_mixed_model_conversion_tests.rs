use bl_import::convert;

/// lme4 and lmerTest calls become lmer()/glmer() with the formula as text,
/// since a BioLang ~ formula cannot hold the `( | )` of a random term.
#[test]
fn lme4_models_become_lmer_and_glmer() {
    let source = r#"
library(lmerTest)
m1 <- lmer(Reaction ~ Days + (Days | Subject), data = sleepstudy)
m2 <- lme4::lmer(score ~ arm * visit + (1 | site/subject), trial, REML = FALSE)
g1 <- glmer(cbind(incidence, size - incidence) ~ period + (1 | herd), data = cbpp, family = binomial)
g2 <- glmer(TICKS ~ YEAR + (1 | BROOD), family = poisson(link = "log"), data = grouse)
"#;
    let out = convert(source, "r", "analysis.R");
    assert!(
        out.contains(r#"lmer("Reaction ~ Days + (Days | Subject)", sleepstudy)"#),
        "{out}"
    );
    assert!(
        out.contains(r#"lmer("score ~ arm * visit + (1 | site/subject)", trial, {reml: false})"#),
        "{out}"
    );
    assert!(
        out.contains(
            r#"glmer("cbind(incidence, size - incidence) ~ period + (1 | herd)", cbpp, "binomial")"#
        ),
        "{out}"
    );
    assert!(
        out.contains(r#"glmer("TICKS ~ YEAR + (1 | BROOD)", grouse, "poisson")"#),
        "{out}"
    );
    assert!(out.contains("no TODO items"), "{out}");
}
