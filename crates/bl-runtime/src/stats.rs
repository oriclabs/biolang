use crate::design;
use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

/// Returns the list of (name, arity) for all stats/math/string builtins.
pub fn stats_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        // Statistics
        ("mean", Arity::Exact(1)),
        ("median", Arity::Exact(1)),
        ("mode", Arity::Exact(1)),
        ("stdev", Arity::Exact(1)),
        ("variance", Arity::Exact(1)),
        ("sum", Arity::Exact(1)),
        ("quantile", Arity::Range(2, 3)),
        ("cor", Arity::Exact(2)),
        ("cor_test", Arity::Range(2, 3)),
        ("unique", Arity::Exact(1)),
        // sample and cumsum are registered via table_ops with flexible arity
        // to support both List and Table dispatch (see call_builtin)
        ("summary", Arity::Exact(1)),
        // Explainable exploratory statistics. These deliberately return
        // structured evidence rather than silently choosing an analysis.
        ("stats_explore", Arity::Range(1, 2)),
        ("stats_compare", Arity::Range(2, 3)),
        ("stats_relationship", Arity::Range(2, 3)),
        ("stats_categories", Arity::Range(1, 2)),
        ("stats_guide", Arity::Range(1, 2)),
        ("stats_explain", Arity::Range(1, 2)),
        ("stats_distribution_plot", Arity::Range(1, 2)),
        ("stats_distribution_ascii", Arity::Range(1, 2)),
        ("stats_normal_diagram", Arity::Range(0, 2)),
        ("stats_visualize", Arity::Range(1, 2)),
        ("stats_preprocess", Arity::Range(1, 2)),
        ("stats_profile", Arity::Range(1, 2)),
        ("stats_missingness", Arity::Range(1, 2)),
        ("stats_design_check", Arity::Range(1, 2)),
        ("stats_transform_preview", Arity::Range(2, 3)),
        ("stats_uncertainty", Arity::Range(1, 2)),
        ("stats_shape", Arity::Range(1, 2)),
        ("stats_normal_qq_plot", Arity::Range(1, 2)),
        ("normal_qq_plot", Arity::Range(1, 2)),
        ("stats_group_plot", Arity::Range(2, 3)),
        ("stats_facet_plot", Arity::Range(2, 3)),
        ("stats_relationship_plot", Arity::Range(2, 3)),
        ("scatterplot_matrix", Arity::Range(1, 2)),
        ("stats_categorical_plot", Arity::Range(1, 2)),
        ("stats_missingness_plot", Arity::Range(1, 2)),
        ("stats_normalization_guide", Arity::Range(1, 2)),
        ("stats_associations", Arity::Range(1, 2)),
        ("stats_scan", Arity::Range(1, 2)),
        ("stats_overview_ascii", Arity::Range(1, 2)),
        ("stats_linear_diagnostics", Arity::Range(2, 3)),
        ("stats_linear_diagnostic_plot", Arity::Range(2, 3)),
        ("stats_report", Arity::Range(1, 2)),
        ("stats_distribution_clues", Arity::Range(1, 2)),
        ("stats_multiple_linear_diagnostics", Arity::Range(2, 3)),
        ("stats_omics_profile", Arity::Range(1, 2)),
        ("stats_robust_linear_diagnostics", Arity::Range(2, 3)),
        ("stats_weighted_summary", Arity::Range(2, 3)),
        ("stats_time_series_diagnostics", Arity::Range(1, 2)),
        ("stats_cluster_diagnostics", Arity::Range(2, 3)),
        ("stats_means", Arity::Range(1, 2)),
        ("stats_decision_map", Arity::Range(0, 1)),
        ("stats_glm_diagnostics", Arity::Range(2, 3)),
        ("stats_random_intercept_model", Arity::Range(3, 4)),
        ("stats_cox_diagnostics", Arity::Range(3, 4)),
        // Reproducible supervised modelling and seasonal forecasting.
        ("predictive_train", Arity::Range(1, 2)),
        ("predictive_predict", Arity::Range(2, 3)),
        ("predictive_compare", Arity::Exact(1)),
        ("predictive_importance_plot", Arity::Range(1, 2)),
        ("predictive_resample_plot", Arity::Range(1, 2)),
        ("seasonal_forecast", Arity::Range(1, 2)),
        ("seasonal_forecast_plot", Arity::Range(1, 2)),
        ("seasonal_components_plot", Arity::Range(1, 2)),
        ("grouped_density_plot", Arity::Range(2, 3)),
        ("grouped_bar_plot", Arity::Range(2, 3)),
        ("grouped_boxplot_plot", Arity::Range(3, 4)),
        ("event_timeline_plot", Arity::Range(1, 2)),
        // Math
        ("sqrt", Arity::Exact(1)),
        ("pow", Arity::Exact(2)),
        ("log", Arity::Exact(1)),
        ("log2", Arity::Exact(1)),
        ("log10", Arity::Exact(1)),
        ("exp", Arity::Exact(1)),
        ("ceil", Arity::Exact(1)),
        ("floor", Arity::Exact(1)),
        ("idiv", Arity::Exact(2)),
        ("round", Arity::Range(1, 2)),
        // Combinatorics, search and ordering
        ("factorial", Arity::Exact(1)),
        ("choose", Arity::Exact(2)),
        ("permutations", Arity::Exact(1)),
        ("is_subsequence", Arity::Exact(2)),
        ("lcs", Arity::Exact(2)),
        ("binary_search", Arity::Exact(2)),
        ("argmin", Arity::Exact(1)),
        ("argmax", Arity::Exact(1)),
        ("swap", Arity::Exact(3)),
        ("substitution_score", Arity::Exact(3)),
        // Suffix structures
        ("suffix_array", Arity::Exact(1)),
        ("lcp_array", Arity::Exact(1)),
        // String
        ("str_replace", Arity::Exact(3)),
        // The core dispatcher supports substr(str, start) and
        // substr(str, start, length). Keep the shared registration compatible.
        // String (extended)
        ("char_at", Arity::Exact(2)),
        ("index_of", Arity::Exact(2)),
        ("str_repeat", Arity::Exact(2)),
        ("pad_left", Arity::Exact(3)),
        ("pad_right", Arity::Exact(3)),
        ("trim_left", Arity::Exact(1)),
        ("trim_right", Arity::Exact(1)),
        ("str_len", Arity::Exact(1)),
        ("format", Arity::AtLeast(1)),
        // Math (extended)
        ("sign", Arity::Exact(1)),
        ("clamp", Arity::Exact(3)),
        ("sin", Arity::Exact(1)),
        ("cos", Arity::Exact(1)),
        ("tan", Arity::Exact(1)),
        ("asin", Arity::Exact(1)),
        ("acos", Arity::Exact(1)),
        ("atan", Arity::Exact(1)),
        ("atan2", Arity::Exact(2)),
        ("is_nan", Arity::Exact(1)),
        ("is_finite", Arity::Exact(1)),
        ("pi", Arity::Exact(0)),
        ("euler", Arity::Exact(0)),
        ("random", Arity::Exact(0)),
        ("random_int", Arity::Exact(2)),
        ("set_seed", Arity::Exact(1)),
        ("power_t_test", Arity::Range(1, 4)),
        ("power_prop_test", Arity::Exact(3)),
        ("power_anova", Arity::Exact(3)),
        ("power_survival", Arity::Exact(2)),
        ("power_cluster", Arity::Exact(5)),
        // ASCII plotting
        ("hist", Arity::Range(1, 2)),
        ("scatter", Arity::Exact(2)),
        // Statistical testing (wraps bio_core::stats_ops)
        ("ttest", Arity::Range(2, 3)),
        ("ttest_paired", Arity::Range(2, 3)),
        ("ttest_one", Arity::Range(2, 3)),
        ("anova", Arity::Range(1, 2)),
        ("kruskal_wallis", Arity::Exact(1)),
        ("tukey_hsd", Arity::Range(1, 2)),
        ("pairwise_ttest", Arity::Range(1, 2)),
        ("chi_square", Arity::Exact(2)),
        ("chi_square_contingency", Arity::Range(1, 2)),
        ("breslow_day_test", Arity::Range(1, 2)),
        ("fisher_exact", Arity::Range(4, 5)),
        ("wilcoxon", Arity::Range(2, 3)),
        ("wilcoxon_paired", Arity::Range(2, 3)),
        ("p_adjust", Arity::Exact(2)),
        ("normalize", Arity::Exact(2)),
        ("lm", Arity::Range(2, 3)),
        // New stats builtins
        ("ks_test", Arity::Exact(2)),
        ("spearman", Arity::Range(2, 3)),
        ("kendall", Arity::Range(2, 3)),
        ("kaplan_meier", Arity::Range(1, 3)),
        ("cox_ph", Arity::Range(3, 4)),
        ("mean_phred", Arity::Exact(1)),
        ("min_phred", Arity::Exact(1)),
        ("max_phred", Arity::Exact(1)),
        ("error_rate", Arity::Exact(1)),
        ("trim_quality", Arity::Exact(2)),
        ("ode_solve", Arity::Exact(3)),
        ("nls", Arity::Range(4, 5)),
        // GLM & clustering
        ("glm", Arity::Range(2, 3)),
        ("kmeans", Arity::Range(2, 3)),
        // Distribution functions
        ("dnorm", Arity::Range(1, 3)),
        ("pnorm", Arity::Range(1, 3)),
        ("qnorm", Arity::Range(1, 3)),
        ("pt", Arity::Exact(2)),
        ("qt", Arity::Exact(2)),
        ("dbinom", Arity::Exact(3)),
        ("pbinom", Arity::Exact(3)),
        ("dpois", Arity::Exact(2)),
        ("ppois", Arity::Exact(2)),
        ("dunif", Arity::Range(1, 3)),
        ("punif", Arity::Range(1, 3)),
        ("dexp", Arity::Range(1, 2)),
        ("pexp", Arity::Range(1, 2)),
        ("rnorm", Arity::Range(1, 3)),
        ("rbinom", Arity::Exact(3)),
        ("rpois", Arity::Exact(2)),
        // Population genetics & RNA-seq normalization
        ("tpm", Arity::Exact(2)),
        ("rpkm", Arity::Range(2, 3)),
        ("hardy_weinberg", Arity::Exact(3)),
        ("fst", Arity::Exact(2)),
        ("ld_decay", Arity::Range(1, 2)),
        // Advanced statistical methods
        ("mutual_information", Arity::Exact(2)),
        ("pca", Arity::Range(1, 3)),
        ("log_rank_test", Arity::Range(3, 4)),
        ("quantile_norm", Arity::Exact(1)),
        ("batch_correct", Arity::Exact(2)),
        ("bootstrap", Arity::Range(2, 3)),
        ("permutation_test", Arity::Range(3, 4)),
        ("power_analysis", Arity::Range(2, 4)),
        ("meta_analysis", Arity::Range(2, 3)),
        ("normalize_counts", Arity::Range(2, 3)),
    ]
}

/// Check if a name is a known stats/math/string builtin.
pub fn is_stats_builtin(name: &str) -> bool {
    matches!(
        name,
        "mean"
            | "median"
            | "mode"
            | "stdev"
            | "variance"
            | "sum"
            | "quantile"
            | "cor"
            | "cor_test"
            | "unique"
            | "sample"
            | "cumsum"
            | "summary"
            | "stats_explore"
            | "stats_compare"
            | "stats_relationship"
            | "stats_categories"
            | "stats_guide"
            | "stats_explain"
            | "stats_distribution_plot"
            | "stats_distribution_ascii"
            | "stats_normal_diagram"
            | "stats_visualize"
            | "stats_preprocess"
            | "stats_profile"
            | "stats_missingness"
            | "stats_design_check"
            | "stats_transform_preview"
            | "stats_uncertainty"
            | "stats_shape"
            | "stats_normal_qq_plot"
            | "normal_qq_plot"
            | "stats_group_plot"
            | "stats_facet_plot"
            | "stats_relationship_plot"
            | "scatterplot_matrix"
            | "stats_categorical_plot"
            | "stats_missingness_plot"
            | "stats_normalization_guide"
            | "stats_associations"
            | "stats_scan"
            | "stats_overview_ascii"
            | "stats_linear_diagnostics"
            | "stats_linear_diagnostic_plot"
            | "stats_report"
            | "stats_distribution_clues"
            | "stats_multiple_linear_diagnostics"
            | "stats_omics_profile"
            | "stats_robust_linear_diagnostics"
            | "stats_weighted_summary"
            | "stats_time_series_diagnostics"
            | "stats_cluster_diagnostics"
            | "stats_means"
            | "stats_decision_map"
            | "stats_glm_diagnostics"
            | "stats_random_intercept_model"
            | "stats_cox_diagnostics"
            | "predictive_train"
            | "predictive_predict"
            | "predictive_compare"
            | "predictive_importance_plot"
            | "predictive_resample_plot"
            | "seasonal_forecast"
            | "seasonal_forecast_plot"
            | "seasonal_components_plot"
            | "grouped_density_plot"
            | "grouped_bar_plot"
            | "grouped_boxplot_plot"
            | "event_timeline_plot"
            | "sqrt"
            | "pow"
            | "log"
            | "log2"
            | "log10"
            | "exp"
            | "ceil"
            | "floor"
            | "idiv"
            | "round"
            | "factorial"
            | "choose"
            | "permutations"
            | "is_subsequence"
            | "lcs"
            | "binary_search"
            | "argmin"
            | "argmax"
            | "swap"
            | "substitution_score"
            | "suffix_array"
            | "lcp_array"
            | "upper"
            | "lower"
            | "trim"
            | "starts_with"
            | "ends_with"
            | "str_replace"
            | "substr"
            | "char_at"
            | "index_of"
            | "str_repeat"
            | "pad_left"
            | "pad_right"
            | "trim_left"
            | "trim_right"
            | "str_len"
            | "format"
            | "sign"
            | "clamp"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "is_nan"
            | "is_finite"
            | "pi"
            | "euler"
            | "random"
            | "random_int"
            | "set_seed"
            | "power_t_test"
            | "power_prop_test"
            | "power_anova"
            | "power_survival"
            | "power_cluster"
            | "hist"
            | "scatter"
            | "ttest"
            | "ttest_paired"
            | "ttest_one"
            | "anova"
            | "kruskal_wallis"
            | "tukey_hsd"
            | "pairwise_ttest"
            | "chi_square"
            | "chi_square_contingency"
            | "breslow_day_test"
            | "fisher_exact"
            | "wilcoxon"
            | "wilcoxon_paired"
            | "p_adjust"
            | "normalize"
            | "lm"
            | "ks_test"
            | "spearman"
            | "kendall"
            | "kaplan_meier"
            | "cox_ph"
            | "mean_phred"
            | "min_phred"
            | "max_phred"
            | "error_rate"
            | "trim_quality"
            | "ode_solve"
            | "nls"
            | "glm"
            | "kmeans"
            | "dnorm"
            | "pnorm"
            | "qnorm"
            | "pt"
            | "qt"
            | "dbinom"
            | "pbinom"
            | "dpois"
            | "ppois"
            | "dunif"
            | "punif"
            | "dexp"
            | "pexp"
            | "rnorm"
            | "rbinom"
            | "rpois"
            | "tpm"
            | "rpkm"
            | "hardy_weinberg"
            | "fst"
            | "ld_decay"
            | "mutual_information"
            | "pca"
            | "log_rank_test"
            | "quantile_norm"
            | "batch_correct"
            | "bootstrap"
            | "permutation_test"
            | "power_analysis"
            | "meta_analysis"
            | "normalize_counts"
    )
}

/// Execute a stats/math/string builtin by name.
pub fn call_stats_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "mean" => builtin_mean(args),
        "median" => builtin_median(args),
        "mode" => builtin_mode(args),
        "stdev" => builtin_stdev(args),
        "variance" => builtin_variance(args),
        "sum" => builtin_sum(args),
        "quantile" => builtin_quantile(args),
        "cor" => builtin_cor(args),
        "cor_test" => builtin_cor_test(args),
        "unique" => builtin_unique(args),
        "sample" => builtin_sample(args),
        "cumsum" => builtin_cumsum(args),
        "summary" => builtin_summary(args),
        "stats_explore"
        | "stats_compare"
        | "stats_relationship"
        | "stats_categories"
        | "stats_guide"
        | "stats_explain"
        | "stats_distribution_plot"
        | "stats_distribution_ascii"
        | "stats_normal_diagram"
        | "stats_visualize"
        | "stats_preprocess"
        | "stats_profile"
        | "stats_missingness"
        | "stats_design_check"
        | "stats_transform_preview"
        | "stats_uncertainty"
        | "stats_shape"
        | "stats_normal_qq_plot"
        | "normal_qq_plot"
        | "stats_group_plot"
        | "stats_facet_plot"
        | "stats_relationship_plot"
        | "scatterplot_matrix"
        | "stats_categorical_plot"
        | "stats_missingness_plot"
        | "stats_normalization_guide"
        | "stats_associations"
        | "stats_scan"
        | "stats_overview_ascii"
        | "stats_linear_diagnostics"
        | "stats_linear_diagnostic_plot"
        | "stats_report"
        | "stats_distribution_clues"
        | "stats_multiple_linear_diagnostics"
        | "stats_omics_profile"
        | "stats_robust_linear_diagnostics"
        | "stats_weighted_summary"
        | "stats_time_series_diagnostics"
        | "stats_cluster_diagnostics"
        | "stats_means"
        | "stats_decision_map"
        | "stats_glm_diagnostics"
        | "stats_random_intercept_model"
        | "stats_cox_diagnostics" => crate::stats_explore::call(name, args),
        "predictive_train"
        | "predictive_predict"
        | "predictive_compare"
        | "predictive_importance_plot"
        | "predictive_resample_plot"
        | "seasonal_forecast"
        | "seasonal_forecast_plot"
        | "seasonal_components_plot" => crate::predictive::call(name, args),
        "grouped_density_plot"
        | "grouped_bar_plot"
        | "grouped_boxplot_plot"
        | "event_timeline_plot" => crate::predictive::call(name, args),
        "sqrt" => builtin_sqrt(args),
        "pow" => builtin_pow(args),
        "log" => builtin_log(args),
        "log2" => builtin_log2(args),
        "log10" => builtin_log10(args),
        "exp" => builtin_exp(args),
        "ceil" => builtin_ceil(args),
        "floor" => builtin_floor(args),
        "idiv" => builtin_idiv(args),
        "factorial" => builtin_factorial(args),
        "choose" => builtin_choose(args),
        "permutations" => builtin_permutations(args),
        "is_subsequence" => builtin_is_subsequence(args),
        "lcs" => builtin_lcs(args),
        "binary_search" => builtin_binary_search(args),
        "argmin" => builtin_argmin(args),
        "argmax" => builtin_argmax(args),
        "swap" => builtin_swap(args),
        "substitution_score" => builtin_substitution_score(args),
        "suffix_array" => builtin_suffix_array(args),
        "lcp_array" => builtin_lcp_array(args),
        "round" => builtin_round(args),
        "upper" => builtin_upper(args),
        "lower" => builtin_lower(args),
        "trim" => builtin_trim(args),
        "starts_with" => builtin_starts_with(args),
        "ends_with" => builtin_ends_with(args),
        "str_replace" => builtin_str_replace(args),
        "substr" => builtin_substr(args),
        "char_at" => builtin_char_at(args),
        "index_of" => builtin_index_of(args),
        "str_repeat" => builtin_str_repeat(args),
        "pad_left" => builtin_pad_left(args),
        "pad_right" => builtin_pad_right(args),
        "trim_left" => builtin_trim_left(args),
        "trim_right" => builtin_trim_right(args),
        "str_len" => builtin_str_len(args),
        "format" => builtin_format(args),
        "sign" => builtin_sign(args),
        "clamp" => builtin_clamp(args),
        "sin" => builtin_trig(args, f64::sin),
        "cos" => builtin_trig(args, f64::cos),
        "tan" => builtin_trig(args, f64::tan),
        "asin" => builtin_trig(args, f64::asin),
        "acos" => builtin_trig(args, f64::acos),
        "atan" => builtin_trig(args, f64::atan),
        "atan2" => builtin_atan2(args),
        "is_nan" => builtin_is_nan(args),
        "is_finite" => builtin_is_finite(args),
        "pi" => Ok(Value::Float(std::f64::consts::PI)),
        "euler" => Ok(Value::Float(std::f64::consts::E)),
        "random" => builtin_random(),
        "random_int" => builtin_random_int(args),
        "set_seed" => builtin_set_seed(args),
        "power_t_test" => builtin_power_t_test(args),
        "power_prop_test" => builtin_power_prop_test(args),
        "power_anova" => builtin_power_anova(args),
        "power_survival" => builtin_power_survival(args),
        "power_cluster" => builtin_power_cluster(args),
        "hist" => builtin_hist(args),
        "scatter" => builtin_scatter(args),
        "ttest" => builtin_ttest(args),
        "ttest_paired" => builtin_ttest_paired(args),
        "ttest_one" => builtin_ttest_one(args),
        "anova" => builtin_anova(args),
        "kruskal_wallis" => builtin_kruskal_wallis(args),
        "tukey_hsd" => builtin_tukey_hsd(args),
        "pairwise_ttest" => builtin_pairwise_ttest(args),
        "chi_square" => builtin_chi_square(args),
        "chi_square_contingency" => builtin_chi_square_contingency(args),
        "breslow_day_test" => builtin_breslow_day_test(args),
        "fisher_exact" => builtin_fisher_exact(args),
        "wilcoxon" => builtin_wilcoxon(args),
        "wilcoxon_paired" => builtin_wilcoxon_paired(args),
        "p_adjust" => builtin_p_adjust(args),
        "normalize" => builtin_normalize(args),
        "lm" => builtin_lm(args),
        "ks_test" => builtin_ks_test(args),
        "spearman" => builtin_spearman(args),
        "kendall" => builtin_kendall(args),
        "kaplan_meier" => {
            // Route Table/Record input to bio_plots (visualization), List input to stats
            if matches!(&args[0], Value::Table(_) | Value::Record(_)) {
                crate::options::require_record("kaplan_meier", &args, 1)?;
                crate::bio_plots::call_bio_plots_builtin("kaplan_meier", args)
            } else {
                builtin_kaplan_meier(args)
            }
        }
        "cox_ph" => builtin_cox_ph(args),
        "mean_phred" => builtin_mean_phred(args),
        "min_phred" => builtin_min_phred(args),
        "max_phred" => builtin_max_phred(args),
        "error_rate" => builtin_error_rate(args),
        "trim_quality" => builtin_trim_quality(args),
        "nls" => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "nls() requires a closure and must be called via HOF dispatch",
            None,
        )),
        "ode_solve" => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "ode_solve() requires a closure and must be called via HOF dispatch",
            None,
        )),
        "glm" => builtin_glm(args),
        "kmeans" => builtin_kmeans(args),
        "dnorm" => builtin_dnorm(args),
        "pnorm" => builtin_pnorm(args),
        "qnorm" => builtin_qnorm(args),
        "pt" => builtin_pt(args),
        "qt" => builtin_qt(args),
        "dbinom" => builtin_dbinom(args),
        "pbinom" => builtin_pbinom(args),
        "dpois" => builtin_dpois(args),
        "ppois" => builtin_ppois(args),
        "dunif" => builtin_dunif(args),
        "punif" => builtin_punif(args),
        "dexp" => builtin_dexp(args),
        "pexp" => builtin_pexp(args),
        "rnorm" => builtin_rnorm(args),
        "rbinom" => builtin_rbinom(args),
        "rpois" => builtin_rpois(args),
        "tpm" => builtin_tpm(args),
        "rpkm" => builtin_rpkm(args),
        "hardy_weinberg" => builtin_hardy_weinberg(args),
        "fst" => builtin_fst(args),
        "ld_decay" => builtin_ld_decay(args),
        "mutual_information" => builtin_mutual_information(args),
        "pca" => builtin_pca(args),
        "log_rank_test" => builtin_log_rank_test(args),
        "quantile_norm" => builtin_quantile_norm(args),
        "batch_correct" => builtin_batch_correct(args),
        "bootstrap" => builtin_bootstrap(args),
        "permutation_test" => builtin_permutation_test(args),
        "power_analysis" => builtin_power_analysis(args),
        "meta_analysis" => builtin_meta_analysis(args),
        "normalize_counts" => builtin_normalize_counts(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown stats builtin '{name}'"),
            None,
        )),
    }
}

// ── Helpers ──────────────────────────────────────────────────────

fn to_f64(val: &Value) -> Option<f64> {
    match val {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn require_num_list(val: &Value, func: &str) -> Result<Vec<f64>> {
    match val {
        Value::List(items) => {
            let mut nums = Vec::with_capacity(items.len());
            for item in items.iter() {
                match to_f64(item) {
                    Some(f) => nums.push(f),
                    None => {
                        return Err(BioLangError::type_error(
                            format!(
                                "{func}() requires List of numbers, found {}",
                                item.type_of()
                            ),
                            None,
                        ))
                    }
                }
            }
            if nums.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("{func}() requires non-empty List"),
                    None,
                ));
            }
            Ok(nums)
        }
        // Quality scores are already stored as Phred values (byte - 33 was done at parse time).
        Value::Quality(scores) => {
            if scores.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("{func}() requires non-empty Quality"),
                    None,
                ));
            }
            Ok(scores.iter().map(|&b| b as f64).collect())
        }
        other => Err(BioLangError::type_error(
            format!("{func}() requires List or Quality, got {}", other.type_of()),
            None,
        )),
    }
}

/// Numbers with a place in an order. The ranks, times or draws of a list with
/// NaN in it mean nothing.
fn require_known_list(val: &Value, func: &str) -> Result<Vec<f64>> {
    let nums = require_num_list(val, func)?;
    match nums.iter().position(|x| x.is_nan()) {
        Some(at) => Err(BioLangError::type_error(
            format!(
                "{func}() value {} is NaN; leave out the values that are missing first",
                at + 1
            ),
            None,
        )),
        None => Ok(nums),
    }
}

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

fn require_num(val: &Value, func: &str) -> Result<f64> {
    to_f64(val).ok_or_else(|| {
        BioLangError::type_error(
            format!("{func}() requires number, got {}", val.type_of()),
            None,
        )
    })
}

fn require_int(val: &Value, func: &str) -> Result<i64> {
    match val {
        Value::Int(n) => Ok(*n),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Int, got {}{}",
                other.type_of(),
                other.int_hint()
            ),
            None,
        )),
    }
}

// ── Statistics ───────────────────────────────────────────────────

fn builtin_mean(args: Vec<Value>) -> Result<Value> {
    let nums = require_num_list(&args[0], "mean")?;
    Ok(Value::Float(bl_core::bio_core::stats_ops::mean(&nums)))
}

fn builtin_median(args: Vec<Value>) -> Result<Value> {
    let mut nums = require_num_list(&args[0], "median")?;
    if nums.iter().any(|x| x.is_nan()) {
        return Ok(Value::Float(f64::NAN));
    }
    nums.sort_by(|a, b| a.order(b));
    let len = nums.len();
    let med = if len % 2 == 0 {
        (nums[len / 2 - 1] + nums[len / 2]) / 2.0
    } else {
        nums[len / 2]
    };
    Ok(Value::Float(med))
}

fn builtin_mode(args: Vec<Value>) -> Result<Value> {
    let nums = require_num_list(&args[0], "mode")?;
    // Equal numbers lie together once sorted, and of two that are as frequent
    // the smaller comes first. Adding 0 makes -0 the same as 0.
    let mut nums: Vec<f64> = nums.into_iter().map(|v| v + 0.0).collect();
    nums.sort_by(f64::total_cmp);
    let mut best = (0, f64::NAN);
    for same in nums.chunk_by(|a, b| a.total_cmp(b).is_eq()) {
        if same.len() > best.0 {
            best = (same.len(), same[0]);
        }
    }
    Ok(Value::Float(best.1))
}

fn builtin_variance(args: Vec<Value>) -> Result<Value> {
    let nums = require_num_list(&args[0], "variance")?;
    if nums.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "variance() requires at least 2 values",
            None,
        ));
    }
    let m = bl_core::bio_core::stats_ops::mean(&nums);
    let var = bl_core::bio_core::stats_ops::variance(&nums, m);
    Ok(Value::Float(var))
}

fn builtin_stdev(args: Vec<Value>) -> Result<Value> {
    let var = builtin_variance(args)?;
    match var {
        Value::Float(v) => Ok(Value::Float(v.sqrt())),
        _ => unreachable!(),
    }
}

fn builtin_sum(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::List(items) => {
            if items.is_empty() {
                return Ok(Value::Int(0));
            }
            let mut has_float = false;
            let mut int_sum: i64 = 0;
            let mut float_sum: f64 = 0.0;
            for item in items.iter() {
                match item {
                    Value::Int(n) => {
                        int_sum += n;
                        float_sum += *n as f64;
                    }
                    Value::Float(f) => {
                        has_float = true;
                        float_sum += f;
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!("sum() requires List of numbers, found {}", other.type_of()),
                            None,
                        ))
                    }
                }
            }
            if has_float {
                Ok(Value::Float(float_sum))
            } else {
                Ok(Value::Int(int_sum))
            }
        }
        other => Err(BioLangError::type_error(
            format!("sum() requires List, got {}", other.type_of()),
            None,
        )),
    }
}

/// `quantile(xs, p)` or `quantile(xs, [p1, p2, ...])`, with `{type: 1..9}`
/// choosing one of Hyndman and Fan's nine definitions as R's `quantile`
/// does. Type 7, linear interpolation between order statistics, is the
/// default, as in R and numpy.
fn builtin_quantile(args: Vec<Value>) -> Result<Value> {
    let mut nums = require_num_list(&args[0], "quantile")?;
    if nums.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "quantile() requires at least one value",
            None,
        ));
    }
    let kind = match args.get(2) {
        None | Some(Value::Nil) => 7,
        Some(Value::Record(options)) => match options.get("type") {
            None => 7,
            Some(Value::Int(t)) if (1..=9).contains(t) => *t as u8,
            Some(other) => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("quantile() type must be an Int from 1 to 9 (as in R), got {other}"),
                    None,
                ))
            }
        },
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "quantile() options must be a Record such as {{type: 7}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let probabilities = match &args[1] {
        Value::List(items) => items
            .iter()
            .map(|p| require_num(p, "quantile"))
            .collect::<Result<Vec<_>>>()?,
        single => vec![require_num(single, "quantile")?],
    };
    if let Some(bad) = probabilities.iter().find(|p| !(0.0..=1.0).contains(*p)) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("quantile() probabilities must be between 0 and 1, got {bad}"),
            None,
        ));
    }
    nums.sort_by(|a, b| a.order(b));
    let values: Vec<Value> = probabilities
        .iter()
        .map(|&p| Value::Float(hyndman_fan_quantile(&nums, p, kind)))
        .collect();
    Ok(match &args[1] {
        Value::List(_) => Value::List(values.into()),
        _ => values.into_iter().next().unwrap_or(Value::Nil),
    })
}

/// Quantile `p` of sorted data by Hyndman and Fan's definition `kind`
/// (1-9), following R's `quantile.default` step for step, its small fuzz
/// for positions that land a rounding error away from a whole number
/// included.
fn hyndman_fan_quantile(sorted: &[f64], p: f64, kind: u8) -> f64 {
    // In order, NaN is last.
    if sorted.last().is_some_and(|x| x.is_nan()) {
        return f64::NAN;
    }
    let n = sorted.len() as f64;
    // The order statistic at 1-based position k, held at the ends.
    let at = |k: f64| sorted[(k.max(1.0).min(n) as usize) - 1];
    let fuzz = 4.0 * f64::EPSILON;
    let (j, h) = if kind <= 3 {
        let nppm = if kind == 3 { n * p - 0.5 } else { n * p };
        let j = (nppm + fuzz).floor();
        let h = match kind {
            1 => f64::from(u8::from(nppm > j)),
            2 => (f64::from(u8::from(nppm > j)) + 1.0) / 2.0,
            _ => f64::from(u8::from(nppm != j || j.rem_euclid(2.0) == 1.0)),
        };
        (j, h)
    } else {
        let (a, b) = match kind {
            4 => (0.0, 1.0),
            5 => (0.5, 0.5),
            6 => (0.0, 0.0),
            7 => (1.0, 1.0),
            8 => (1.0 / 3.0, 1.0 / 3.0),
            _ => (3.0 / 8.0, 3.0 / 8.0),
        };
        let nppm = a + p * (n + 1.0 - a - b);
        let j = (nppm + fuzz).floor();
        let mut h = nppm - j;
        if h.abs() < fuzz {
            h = 0.0;
        }
        (j, h)
    };
    let (low, high) = (at(j), at(j + 1.0));
    if h == 0.0 {
        low
    } else if h == 1.0 {
        high
    } else if low == high {
        low
    } else {
        (1.0 - h) * low + h * high
    }
}

/// `cor_test(x, y, {method, alternative, conf_level, exact})`: a correlation
/// with its test, as R's `cor.test`. Pearson's (the default) gives the t
/// statistic on n - 2 degrees of freedom and a Fisher-z confidence interval;
/// `method: "spearman"` and `"kendall"` give the same record as `spearman()`
/// and `kendall()`, with the same `alternative`.
fn builtin_cor_test(args: Vec<Value>) -> Result<Value> {
    let options = inference_options(
        &args,
        2,
        "cor_test",
        &["method", "alternative", "conf_level", "exact"],
    )?;
    let text = |key: &str, default: &str| -> Result<String> {
        match options.and_then(|o| o.get(key)) {
            None => Ok(default.to_string()),
            Some(Value::Str(s)) => Ok(s.clone()),
            Some(other) => Err(BioLangError::type_error(
                format!("cor_test() {key} must be a Str, got {}", other.type_of()),
                None,
            )),
        }
    };
    let method = text("method", "pearson")?;
    crate::options::one_of(
        "cor_test",
        "method",
        &method,
        &["pearson", "spearman", "kendall"],
    )?;
    let alternative = text("alternative", "two.sided")?;
    let alternative = match alternative.as_str() {
        "two_sided" | "two-sided" => "two.sided".to_string(),
        _ => alternative,
    };
    crate::options::one_of(
        "cor_test",
        "alternative",
        &alternative,
        &["two.sided", "less", "greater"],
    )?;
    if method != "pearson" {
        let mut o = RecordMap::new();
        if let Some(exact) = options.and_then(|o| o.get("exact")) {
            o.insert("exact".into(), exact.clone());
        }
        o.insert("alternative".into(), Value::Str(alternative.clone()));
        let forwarded = vec![args[0].clone(), args[1].clone(), Value::Record(o.into())];
        let result = if method == "spearman" {
            builtin_spearman(forwarded)?
        } else {
            builtin_kendall(forwarded)?
        };
        let Value::Record(fields) = result else {
            return Ok(result);
        };
        let mut fields = (*fields).clone();
        fields.insert(
            "estimate".into(),
            fields.get("coefficient").cloned().unwrap_or(Value::Nil),
        );
        fields.insert("method".into(), Value::Str(method));
        fields.insert("alternative".into(), Value::Str(alternative));
        return Ok(Value::Record(fields.into()));
    }

    let x = require_known_list(&args[0], "cor_test")?;
    let y = require_known_list(&args[1], "cor_test")?;
    if x.len() != y.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "cor_test() requires Lists of equal length",
            None,
        ));
    }
    if x.len() < 3 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "cor_test() needs at least 3 pairs of values",
            None,
        ));
    }
    let conf_level = match options.and_then(|o| o.get("conf_level")) {
        None => 0.95,
        Some(v) => match v.as_float() {
            Some(c) if c > 0.0 && c < 1.0 => c,
            _ => {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("cor_test() conf_level must be a number between 0 and 1, got {v}"),
                    None,
                ))
            }
        },
    };
    let n = x.len() as f64;
    let r = bl_core::bio_core::stats_ops::pearson_correlation(&x, &y);
    let df = n - 2.0;
    let t = r * (df / (1.0 - r * r)).sqrt();
    let upper = bl_core::bio_core::stats_ops::students_t_sf(t, df);
    let p_value = match alternative.as_str() {
        "greater" => upper,
        "less" => 1.0 - upper,
        _ => (2.0 * upper.min(1.0 - upper)).min(1.0),
    };
    // Fisher's z, as R gives it; it needs four pairs.
    let conf_int = if x.len() > 3 {
        let z = r.atanh();
        let sigma = 1.0 / (n - 3.0).sqrt();
        let q = |p: f64| bl_core::bio_core::stats_ops::normal_quantile(p);
        let (lo, hi) = match alternative.as_str() {
            "less" => (f64::NEG_INFINITY, z + sigma * q(conf_level)),
            "greater" => (z - sigma * q(conf_level), f64::INFINITY),
            _ => {
                let half = sigma * q((1.0 + conf_level) / 2.0);
                (z - half, z + half)
            }
        };
        Value::List(vec![Value::Float(lo.tanh()), Value::Float(hi.tanh())].into())
    } else {
        Value::Nil
    };
    Ok(make_record(vec![
        ("method", Value::Str("pearson".into())),
        ("estimate", Value::Float(r)),
        ("coefficient", Value::Float(r)),
        ("statistic", Value::Float(t)),
        ("df", Value::Float(df)),
        ("p_value", Value::Float(p_value)),
        ("pvalue", Value::Float(p_value)),
        ("alternative", Value::Str(alternative)),
        ("conf_level", Value::Float(conf_level)),
        ("conf_int", conf_int),
        ("n", Value::Int(x.len() as i64)),
    ]))
}

fn builtin_cor(args: Vec<Value>) -> Result<Value> {
    let xs = require_num_list(&args[0], "cor")?;
    let ys = require_num_list(&args[1], "cor")?;
    if xs.len() != ys.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "cor() requires Lists of equal length",
            None,
        ));
    }
    if xs.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "cor() requires at least 2 values",
            None,
        ));
    }
    let n = xs.len() as f64;
    let mean_x: f64 = xs.iter().sum::<f64>() / n;
    let mean_y: f64 = ys.iter().sum::<f64>() / n;
    let mut cov = 0.0;
    let mut var_x = 0.0;
    let mut var_y = 0.0;
    for i in 0..xs.len() {
        let dx = xs[i] - mean_x;
        let dy = ys[i] - mean_y;
        cov += dx * dy;
        var_x += dx * dx;
        var_y += dy * dy;
    }
    let denom = (var_x * var_y).sqrt();
    if denom == 0.0 {
        return Ok(Value::Float(f64::NAN));
    }
    Ok(Value::Float(cov / denom))
}

fn builtin_unique(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::List(items) => {
            // Bucketed by a cheap key, then confirmed with the real equality.
            // This used to scan everything kept so far for each element, which
            // is fine for the handful of values an example holds and quadratic
            // on anything real: the distinct 8-mers of a one-megabase sequence
            // took just under four minutes, against 141 ms for a Python set.
            //
            // Value holds floats, so it cannot derive Hash. The key is its
            // display form, which may collide across types — 1 and 1.0 both
            // render as "1" — so a bucket is a candidate list, not an answer,
            // and membership is still decided by `==`. Order of first
            // appearance is preserved, as before.
            let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
            let mut seen: Vec<Value> = Vec::new();
            for item in items.iter() {
                let key = format!("{item}");
                let bucket = buckets.entry(key).or_default();
                if bucket.iter().any(|&i| &seen[i] == item) {
                    continue;
                }
                bucket.push(seen.len());
                seen.push(item.clone());
            }
            Ok(Value::List((seen).into()))
        }
        other => Err(BioLangError::type_error(
            format!("unique() requires List, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_sample(args: Vec<Value>) -> Result<Value> {
    let items = match &args[0] {
        Value::List(l) => l,
        other => {
            return Err(BioLangError::type_error(
                format!("sample() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };
    // Without a count, sample() draws five like sample(table), or the whole
    // list in a random order when it is shorter.
    let n = match args.get(1) {
        None | Some(Value::Nil) => 5.min(items.len()),
        Some(value) => {
            let n = require_int(value, "sample")?;
            if n < 0 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("sample() n must not be negative, got {n}"),
                    None,
                ));
            }
            n as usize
        }
    };
    if n > items.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("sample() n ({n}) exceeds list length ({})", items.len()),
            None,
        ));
    }

    let result: Vec<Value> = sample_indices(items.len(), n)
        .into_iter()
        .map(|i| items[i].clone())
        .collect();
    Ok(Value::List((result).into()))
}

/// `n` distinct indices below `len` in a random order (a partial
/// Fisher-Yates shuffle), from the generator `set_seed` controls.
pub(crate) fn sample_indices(len: usize, n: usize) -> Vec<usize> {
    let n = n.min(len);
    let mut indices: Vec<usize> = (0..len).collect();
    for i in 0..n {
        let j = i + (xorshift_next_u64() % (len - i) as u64) as usize;
        indices.swap(i, j);
    }
    indices.truncate(n);
    indices
}

fn builtin_cumsum(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::List(items) => {
            let mut result = Vec::with_capacity(items.len());
            let mut has_float = false;
            let mut int_sum: i64 = 0;
            let mut float_sum: f64 = 0.0;

            for item in items.iter() {
                match item {
                    Value::Int(n) => {
                        int_sum += n;
                        float_sum += *n as f64;
                        if has_float {
                            result.push(Value::Float(float_sum));
                        } else {
                            result.push(Value::Int(int_sum));
                        }
                    }
                    Value::Float(f) => {
                        has_float = true;
                        float_sum += f;
                        // Convert previous Int entries to Float
                        for v in &mut result {
                            if let Value::Int(n) = v {
                                *v = Value::Float(*n as f64);
                            }
                        }
                        result.push(Value::Float(float_sum));
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "cumsum() requires List of numbers, found {}",
                                other.type_of()
                            ),
                            None,
                        ))
                    }
                }
            }
            Ok(Value::List((result).into()))
        }
        other => Err(BioLangError::type_error(
            format!("cumsum() requires List, got {}", other.type_of()),
            None,
        )),
    }
}

// ── summary(table) ──────────────────────────────────────────────

fn builtin_summary(args: Vec<Value>) -> Result<Value> {
    // Handle List input: return a record with basic numeric stats
    if let Value::List(items) = &args[0] {
        let nums: Vec<f64> = items.iter().filter_map(to_f64).collect();
        if nums.is_empty() {
            let mut m = RecordMap::new();
            m.insert("count".to_string(), Value::Int(items.len() as i64));
            m.insert("numeric".to_string(), Value::Int(0));
            return Ok(Value::Record((m).into()));
        }
        let count = nums.len();
        let sum: f64 = nums.iter().sum();
        let mean_val = sum / count as f64;
        let mut sorted = nums.clone();
        sorted.sort_by(|a, b| a.order(b));
        let median_val = if sorted[count - 1].is_nan() {
            f64::NAN
        } else if count.is_multiple_of(2) {
            (sorted[count / 2 - 1] + sorted[count / 2]) / 2.0
        } else {
            sorted[count / 2]
        };
        let variance: f64 = nums.iter().map(|x| (x - mean_val).powi(2)).sum::<f64>()
            / (count as f64 - 1.0).max(1.0);
        let sd_val = variance.sqrt();
        let mut m = RecordMap::new();
        m.insert("count".to_string(), Value::Int(count as i64));
        m.insert("min".to_string(), Value::Float(sorted[0]));
        m.insert("max".to_string(), Value::Float(sorted[count - 1]));
        m.insert("mean".to_string(), Value::Float(mean_val));
        m.insert("median".to_string(), Value::Float(median_val));
        m.insert("sd".to_string(), Value::Float(sd_val));
        return Ok(Value::Record((m).into()));
    }

    let table = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!("summary() requires Table or List, got {}", other.type_of()),
                None,
            ))
        }
    };

    let out_columns = vec![
        "column".to_string(),
        "type".to_string(),
        "count".to_string(),
        "min".to_string(),
        "max".to_string(),
        "mean".to_string(),
    ];

    let mut out_rows: Vec<Vec<Value>> = Vec::new();

    for (ci, col_name) in table.columns.iter().enumerate() {
        let mut count = 0i64;
        let mut nums: Vec<f64> = Vec::new();
        let mut first_type: Option<String> = None;
        let mut all_same_type = true;

        for row in table.rows.iter() {
            let val = &row[ci];
            if !matches!(val, Value::Nil) {
                count += 1;
                let t = format!("{}", val.type_of());
                if let Some(ref ft) = first_type {
                    if t != *ft {
                        all_same_type = false;
                    }
                } else {
                    first_type = Some(t);
                }
                if let Some(n) = to_f64(val) {
                    nums.push(n);
                }
            }
        }

        let type_name = if all_same_type {
            first_type.unwrap_or_else(|| "nil".to_string())
        } else {
            "mixed".to_string()
        };

        let (min_val, max_val, mean_val) = if nums.is_empty() {
            (Value::Nil, Value::Nil, Value::Nil)
        } else {
            let min = nums.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let mean = nums.iter().sum::<f64>() / nums.len() as f64;
            (Value::Float(min), Value::Float(max), Value::Float(mean))
        };

        out_rows.push(vec![
            Value::Str(col_name.clone()),
            Value::Str(type_name),
            Value::Int(count),
            min_val,
            max_val,
            mean_val,
        ]);
    }

    Ok(Value::Table(Table::new(out_columns, out_rows)))
}

// ── Math ─────────────────────────────────────────────────────────

fn builtin_sqrt(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "sqrt")?;
    Ok(Value::Float(n.sqrt()))
}

fn builtin_pow(args: Vec<Value>) -> Result<Value> {
    let base = require_num(&args[0], "pow")?;
    let e = require_num(&args[1], "pow")?;
    Ok(Value::Float(base.powf(e)))
}

fn builtin_log(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "log")?;
    Ok(Value::Float(n.ln()))
}

fn builtin_log2(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "log2")?;
    Ok(Value::Float(n.log2()))
}

fn builtin_log10(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "log10")?;
    Ok(Value::Float(n.log10()))
}

fn builtin_exp(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "exp")?;
    Ok(Value::Float(n.exp()))
}

fn builtin_ceil(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "ceil")?;
    Ok(Value::Int(n.ceil() as i64))
}

fn builtin_floor(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "floor")?;
    Ok(Value::Int(n.floor() as i64))
}

/// Int division rounding toward zero: what `/` gave for two Ints before it
/// divided as R and Python do. With `%`, idiv(a, b) * b + a % b == a.
fn builtin_idiv(args: Vec<Value>) -> Result<Value> {
    let (Value::Int(a), Value::Int(b)) = (&args[0], &args[1]) else {
        return Err(BioLangError::type_error(
            format!(
                "idiv() divides two Ints, rounding toward zero; got {} and {}. For Floats use floor(a / b) or int(a / b)",
                args[0].type_of(),
                args[1].type_of()
            ),
            None,
        ));
    };
    if *b == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::DivisionByZero,
            "idiv(): division by zero",
            None,
        ));
    }
    a.checked_div(*b).map(Value::Int).ok_or_else(|| {
        BioLangError::type_error(
            "integer overflow in 'idiv': the result does not fit in a 64-bit Int",
            None,
        )
    })
}

/// `round(x, places)`: x rounded to `places` decimals, deciding on the exact
/// binary value of x. A literal 2.675 is stored as 2.67499999999999982..., so
/// it rounds to 2.67, as in Python and R; scaling first made the product
/// exactly 267.5 and gave 2.68. A value that is exactly halfway (0.125, 2.5)
/// rounds away from zero, so round(0.125, 2) is 0.13 and round(2.5) is 3;
/// Python and R round those ties to even (0.12 and 2).
pub(crate) fn round_places(x: f64, places: i64) -> f64 {
    // 10^places is exact up to 10^22; past that (or below 0) scaling is as
    // good as it gets.
    if !(0..=22).contains(&places) || !x.is_finite() {
        let factor = 10f64.powi(places as i32);
        return (x * factor).round() / factor;
    }
    let factor = 10f64.powi(places as i32);
    let scaled = x * factor;
    if !scaled.is_finite() {
        return x;
    }
    let mut rounded = scaled.round();
    if (scaled - scaled.trunc()).abs() == 0.5 {
        // Halfway only after the product was rounded: the rounding error of
        // the product (exact, by Dekker's two-product) says on which side of
        // the tie x really is.
        let error = product_error(x, factor, scaled);
        if error > 0.0 {
            rounded = scaled.ceil();
        } else if error < 0.0 {
            rounded = scaled.floor();
        }
    }
    rounded / factor
}

/// The exact `a * b - product` for `product = a * b` rounded (Dekker's
/// two-product, without relying on a hardware FMA).
fn product_error(a: f64, b: f64, product: f64) -> f64 {
    fn split(v: f64) -> (f64, f64) {
        let t = 134_217_729.0 * v; // 2^27 + 1
        let high = t - (t - v);
        (high, v - high)
    }
    let (a_high, a_low) = split(a);
    let (b_high, b_low) = split(b);
    ((a_high * b_high - product) + a_high * b_low + a_low * b_high) + a_low * b_low
}

fn builtin_round(args: Vec<Value>) -> Result<Value> {
    let n = require_num(&args[0], "round")?;
    if args.len() > 1 {
        let places = require_int(&args[1], "round")?;
        Ok(Value::Float(round_places(n, places)))
    } else {
        Ok(Value::Int(n.round() as i64))
    }
}

// ── String ───────────────────────────────────────────────────────

fn builtin_upper(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "upper")?;
    Ok(Value::Str(s.to_uppercase()))
}

fn builtin_lower(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "lower")?;
    Ok(Value::Str(s.to_lowercase()))
}

fn builtin_trim(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "trim")?;
    Ok(Value::Str(s.trim().to_string()))
}

fn builtin_starts_with(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "starts_with")?;
    let prefix = require_str(&args[1], "starts_with")?;
    Ok(Value::Bool(s.starts_with(prefix)))
}

fn builtin_ends_with(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "ends_with")?;
    let suffix = require_str(&args[1], "ends_with")?;
    Ok(Value::Bool(s.ends_with(suffix)))
}

fn builtin_str_replace(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "str_replace")?;
    let from = require_str(&args[1], "str_replace")?;
    let to = require_str(&args[2], "str_replace")?;
    Ok(Value::Str(s.replace(from, to)))
}

fn builtin_substr(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "substr")?;
    let start = bl_core::bio_rows::whole_number(&args[1], "substr")?;
    let length = bl_core::bio_rows::whole_number(&args[2], "substr")?;
    let chars: Vec<char> = s.chars().collect();
    let start = start.min(chars.len());
    let end = start.saturating_add(length).min(chars.len());
    let result: String = chars[start..end].iter().collect();
    Ok(Value::Str(result))
}

// ── ASCII Plotting ───────────────────────────────────────────────

fn builtin_hist(args: Vec<Value>) -> Result<Value> {
    let nums = require_num_list(&args[0], "hist")?;
    let bins = if args.len() > 1 {
        crate::arguments::draws(&args[1], "hist")?
    } else {
        10
    };

    if bins == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "hist() bins must be > 0",
            None,
        ));
    }
    if nums.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "hist() requires at least one value",
            None,
        ));
    }

    let min_val = nums.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_val = nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max);

    if min_val == max_val {
        return Ok(Value::Str(format!(
            "All values = {min_val} (n={})",
            nums.len()
        )));
    }

    let bin_width = (max_val - min_val) / bins as f64;
    let mut counts = vec![0usize; bins];

    for &val in &nums {
        let mut idx = ((val - min_val) / bin_width) as usize;
        if idx >= bins {
            idx = bins - 1;
        }
        counts[idx] += 1;
    }

    let max_count = *counts.iter().max().unwrap_or(&1);
    let bar_max = 40;

    let mut output = format!("Histogram (n={}, bins={}):", nums.len(), bins);
    for (i, &count) in counts.iter().enumerate() {
        let lo = min_val + i as f64 * bin_width;
        let hi = lo + bin_width;
        let bar_len = if max_count > 0 {
            (count as f64 / max_count as f64 * bar_max as f64) as usize
        } else {
            0
        };
        let bar: String = "\u{2588}".repeat(bar_len);
        let bracket = if i == bins - 1 { "]" } else { ")" };
        output.push_str(&format!(
            "\n  [{lo:>8.1}, {hi:>8.1}{bracket} |{bar} {count}"
        ));
    }

    Ok(Value::Str(output))
}

fn builtin_scatter(args: Vec<Value>) -> Result<Value> {
    let xs = require_num_list(&args[0], "scatter")?;
    let ys = require_num_list(&args[1], "scatter")?;

    if xs.len() != ys.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "scatter() requires Lists of equal length",
            None,
        ));
    }

    if xs.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "scatter() received empty lists",
            None,
        ));
    }

    // Build a 2-column table and delegate to the SVG plot function
    let rows: Vec<Vec<Value>> = xs
        .iter()
        .zip(ys.iter())
        .map(|(x, y)| vec![Value::Float(*x), Value::Float(*y)])
        .collect();
    let table = Value::Table(bl_core::value::Table::new(
        vec!["x".into(), "y".into()],
        rows,
    ));
    crate::plot::call_plot_builtin("plot", vec![table])
}

// ── Statistical Testing (wraps bio_core::stats_ops) ─────────────

fn make_record(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = RecordMap::new();
    for (k, v) in pairs {
        map.insert(k.to_string(), v);
    }
    Value::Record((map).into())
}

// ── String builtins (extended) ──────────────────────────────────

fn builtin_char_at(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "char_at")?;
    let idx = bl_core::bio_rows::whole_number(&args[1], "char_at")?;
    match s.chars().nth(idx) {
        Some(ch) => Ok(Value::Str(ch.to_string())),
        None => Ok(Value::Nil),
    }
}

fn builtin_index_of(args: Vec<Value>) -> Result<Value> {
    // The position of an item in a list, -1 when it is absent, as for text.
    if let Value::List(items) = &args[0] {
        let found = items.iter().position(|item| *item == args[1]);
        return Ok(Value::Int(found.map_or(-1, |i| i as i64)));
    }
    let s = require_str(&args[0], "index_of")?;
    let sub = require_str(&args[1], "index_of")?;
    // A character position, as str_len and char_at count, not a byte offset.
    match s.find(sub) {
        Some(pos) => Ok(Value::Int(s[..pos].chars().count() as i64)),
        None => Ok(Value::Int(-1)),
    }
}

fn builtin_str_repeat(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "str_repeat")?;
    let n = usize::try_from(require_int(&args[1], "str_repeat")?.max(0)).unwrap_or(usize::MAX);
    bl_core::memory::ensure(s.len().saturating_mul(n), "str_repeat()")?;
    Ok(Value::Str(s.repeat(n)))
}

fn builtin_pad_left(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "pad_left")?;
    let width = require_int(&args[1], "pad_left")?.max(0) as usize;
    let pad = require_str(&args[2], "pad_left")?;
    let pad_char = pad.chars().next().unwrap_or(' ');
    // Widths count characters, so "é" is one wide.
    let length = s.chars().count();
    if length >= width {
        Ok(Value::Str(s.to_string()))
    } else {
        let padding: String = std::iter::repeat_n(pad_char, width - length).collect();
        Ok(Value::Str(format!("{padding}{s}")))
    }
}

fn builtin_pad_right(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "pad_right")?;
    let width = require_int(&args[1], "pad_right")?.max(0) as usize;
    let pad = require_str(&args[2], "pad_right")?;
    let pad_char = pad.chars().next().unwrap_or(' ');
    // Widths count characters, so "é" is one wide.
    let length = s.chars().count();
    if length >= width {
        Ok(Value::Str(s.to_string()))
    } else {
        let padding: String = std::iter::repeat_n(pad_char, width - length).collect();
        Ok(Value::Str(format!("{s}{padding}")))
    }
}

fn builtin_trim_left(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "trim_left")?;
    Ok(Value::Str(s.trim_start().to_string()))
}

fn builtin_trim_right(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "trim_right")?;
    Ok(Value::Str(s.trim_end().to_string()))
}

fn builtin_str_len(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "str_len")?;
    Ok(Value::Int(s.chars().count() as i64))
}

fn builtin_format(args: Vec<Value>) -> Result<Value> {
    let template = require_str(&args[0], "format")?;
    let mut result = template.to_string();
    for (i, arg) in args[1..].iter().enumerate() {
        let placeholder = format!("{{{i}}}");
        result = result.replace(&placeholder, &format!("{arg}"));
    }
    // Also support {} for sequential replacement
    for arg in &args[1..] {
        if let Some(pos) = result.find("{}") {
            result = format!("{}{}{}", &result[..pos], arg, &result[pos + 2..]);
        }
    }
    Ok(Value::Str(result))
}

// ── Math builtins (extended) ────────────────────────────────────

fn builtin_sign(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Int(n) => Ok(Value::Int(n.signum())),
        Value::Float(f) => {
            if f.is_nan() {
                Ok(Value::Float(f64::NAN))
            } else if *f == 0.0 {
                // signum gives 1 for 0.0 and -1 for -0.0; zero has no sign.
                Ok(Value::Float(0.0))
            } else {
                Ok(Value::Float(f.signum()))
            }
        }
        other => Err(BioLangError::type_error(
            format!("sign() requires number, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_clamp(args: Vec<Value>) -> Result<Value> {
    let val = to_f64(&args[0]).ok_or_else(|| {
        BioLangError::type_error(
            format!("clamp() requires number, got {}", args[0].type_of()),
            None,
        )
    })?;
    let lo = to_f64(&args[1])
        .ok_or_else(|| BioLangError::type_error("clamp() min must be number", None))?;
    let hi = to_f64(&args[2])
        .ok_or_else(|| BioLangError::type_error("clamp() max must be number", None))?;
    Ok(Value::Float(val.clamp(lo, hi)))
}

fn builtin_trig(args: Vec<Value>, f: fn(f64) -> f64) -> Result<Value> {
    let x = to_f64(&args[0]).ok_or_else(|| {
        BioLangError::type_error(
            format!("trig function requires number, got {}", args[0].type_of()),
            None,
        )
    })?;
    Ok(Value::Float(f(x)))
}

fn builtin_atan2(args: Vec<Value>) -> Result<Value> {
    let y = to_f64(&args[0])
        .ok_or_else(|| BioLangError::type_error("atan2() requires number", None))?;
    let x = to_f64(&args[1])
        .ok_or_else(|| BioLangError::type_error("atan2() requires number", None))?;
    Ok(Value::Float(y.atan2(x)))
}

fn builtin_is_nan(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Float(f) => Ok(Value::Bool(f.is_nan())),
        Value::Int(_) => Ok(Value::Bool(false)),
        other => Err(BioLangError::type_error(
            format!("is_nan() requires number, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_is_finite(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Float(f) => Ok(Value::Bool(f.is_finite())),
        Value::Int(_) => Ok(Value::Bool(true)),
        other => Err(BioLangError::type_error(
            format!("is_finite() requires number, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_random() -> Result<Value> {
    Ok(Value::Float(xorshift_f64()))
}

fn builtin_random_int(args: Vec<Value>) -> Result<Value> {
    let lo = require_int(&args[0], "random_int")?;
    let hi = require_int(&args[1], "random_int")?;
    if lo >= hi {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "random_int() requires lo < hi",
            None,
        ));
    }
    let range = (hi - lo) as u64;
    let val = lo + (xorshift_next_u64() % range) as i64;
    Ok(Value::Int(val))
}

// ── Statistical testing (wraps bio_core::stats_ops) ─────────────

/// The options record for an inference builtin, checked against the keys that
/// builtin actually reads.
///
/// Unknown keys used to be dropped in silence, which is the worst way to be
/// wrong: `ttest(a, b, {welch: true})` returned the pooled-variance result with
/// no indication that the request had gone nowhere, and so did a mistyped
/// `{varianse: "welch"}`. The call looks deliberate and correct on the page and
/// answers a different question. Welch was available the whole time, spelled
/// `{variance: "welch"}`.
///
/// `known` is every key this builtin reads, including the ones the shared
/// helpers read on its behalf, because they differ from builtin to builtin --
/// `anova` takes neither `alternative` nor `confidence`, and accepting them
/// there would put the silence back.
fn inference_options<'a>(
    args: &'a [Value],
    index: usize,
    function: &str,
    known: &[&str],
) -> Result<Option<&'a RecordMap>> {
    match args.get(index) {
        None => Ok(None),
        Some(Value::Record(options)) => {
            for key in options.keys() {
                if known.contains(&key.as_str()) {
                    continue;
                }
                let mut error = BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "{function}() does not take an option called '{key}' - it accepts {}",
                        known
                            .iter()
                            .map(|k| format!("'{k}'"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    None,
                );
                if let Some(nearest) = nearest_option(key, known) {
                    error = error.with_suggestion(format!("did you mean '{nearest}'?"));
                }
                return Err(error);
            }
            Ok(Some(options))
        }
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{function}() options must be Record, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// The accepted option closest to what was written, if one is close enough.
fn nearest_option(given: &str, known: &[&str]) -> Option<String> {
    let limit = bl_core::hints::suggestion_limit(given);
    known
        .iter()
        .map(|candidate| (candidate, crate::builtins::levenshtein(given, candidate)))
        .filter(|(_, distance)| *distance <= limit)
        .min_by_key(|(_, distance)| *distance)
        .map(|(candidate, _)| (*candidate).to_string())
}

fn inference_alternative(options: Option<&RecordMap>, function: &str) -> Result<String> {
    let raw = options
        .and_then(|values| values.get("alternative"))
        .and_then(Value::as_str)
        .unwrap_or("two_sided");
    match raw {
        "two_sided" | "two-sided" | "two.sided" => Ok("two_sided".into()),
        "less" | "greater" => Ok(raw.into()),
        _ => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{function}() alternative must be 'two_sided', 'less', or 'greater'"),
            None,
        )),
    }
}

fn inference_confidence(options: Option<&RecordMap>, function: &str) -> Result<f64> {
    let confidence = options
        .and_then(|values| values.get("confidence"))
        .and_then(to_f64)
        .unwrap_or(0.95);
    if !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{function}() confidence must be between 0 and 1"),
            None,
        ));
    }
    Ok(confidence)
}

fn t_p_value(statistic: f64, df: f64, alternative: &str) -> f64 {
    // Each tail from the side that computes it, rather than from one minus the
    // other: the subtraction is exact only where the answer is uninteresting.
    match alternative {
        "less" => bl_core::bio_core::stats_ops::students_t_cdf(statistic, df),
        "greater" => bl_core::bio_core::stats_ops::students_t_sf(statistic, df),
        _ => 2.0 * bl_core::bio_core::stats_ops::students_t_sf(statistic.abs(), df),
    }
}

fn t_confidence_interval(
    estimate: f64,
    standard_error: f64,
    df: f64,
    alternative: &str,
    confidence: f64,
) -> (Value, Value) {
    let probability = if alternative == "two_sided" {
        0.5 * (1.0 + confidence)
    } else {
        confidence
    };
    let critical = bl_core::bio_core::stats_ops::students_t_quantile(probability, df);
    match alternative {
        "less" => (
            Value::Nil,
            Value::Float(estimate + critical * standard_error),
        ),
        "greater" => (
            Value::Float(estimate - critical * standard_error),
            Value::Nil,
        ),
        _ => (
            Value::Float(estimate - critical * standard_error),
            Value::Float(estimate + critical * standard_error),
        ),
    }
}

fn interval_record(lower: Value, upper: Value) -> Value {
    make_record(vec![("lower", lower), ("upper", upper)])
}

fn standardized_effect(estimate: f64, standard_deviation: f64) -> Value {
    if standard_deviation > 0.0 && standard_deviation.is_finite() {
        Value::Float(estimate / standard_deviation)
    } else {
        Value::Nil
    }
}

fn builtin_ttest(args: Vec<Value>) -> Result<Value> {
    let a = require_num_list(&args[0], "ttest")?;
    let b = require_num_list(&args[1], "ttest")?;
    let options = inference_options(
        &args,
        2,
        "ttest",
        &["alternative", "confidence", "variance"],
    )?;
    let alternative = inference_alternative(options, "ttest")?;
    let confidence = inference_confidence(options, "ttest")?;
    let variance_method = options
        .and_then(|values| values.get("variance"))
        .and_then(Value::as_str)
        .unwrap_or("welch");
    let equal_variance = match variance_method {
        "pooled" | "equal" | "student" => true,
        "welch" | "unequal" => false,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "ttest() variance must be 'pooled' or 'welch'",
                None,
            ))
        }
    };
    let res =
        bl_core::bio_core::stats_ops::t_test_with_variance(&a, &b, &alternative, equal_variance)
            .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    let mean_difference = res.mean_a - res.mean_b;
    let (confidence_lower, confidence_upper) = t_confidence_interval(
        mean_difference,
        res.standard_error,
        res.df,
        &alternative,
        confidence,
    );
    let pooled_variance = ((a.len() - 1) as f64 * res.variance_a
        + (b.len() - 1) as f64 * res.variance_b)
        / (a.len() + b.len() - 2) as f64;
    let cohens_d = standardized_effect(mean_difference, pooled_variance.sqrt());
    let hedges_correction = 1.0 - 3.0 / (4.0 * (a.len() + b.len()) as f64 - 9.0);
    let hedges_g = match cohens_d {
        Value::Float(value) => Value::Float(value * hedges_correction),
        _ => Value::Nil,
    };
    let method = if equal_variance {
        "student_pooled"
    } else {
        "welch"
    };
    Ok(make_record(vec![
        ("method", Value::Str(method.into())),
        ("alternative", Value::Str(alternative)),
        ("t_statistic", Value::Float(res.statistic)),
        ("statistic", Value::Float(res.statistic)),
        ("p_value", Value::Float(res.p_value)),
        ("pvalue", Value::Float(res.p_value)),
        ("df", Value::Float(res.df)),
        ("mean_a", Value::Float(res.mean_a)),
        ("mean_b", Value::Float(res.mean_b)),
        ("mean_diff", Value::Float(mean_difference)),
        ("standard_error", Value::Float(res.standard_error)),
        ("confidence_level", Value::Float(confidence)),
        (
            "confidence_interval",
            interval_record(confidence_lower.clone(), confidence_upper.clone()),
        ),
        ("confidence_lower", confidence_lower),
        ("confidence_upper", confidence_upper),
        ("effect_size", cohens_d.clone()),
        ("effect_size_name", Value::Str("cohens_d_pooled_sd".into())),
        ("cohens_d", cohens_d),
        ("hedges_g", hedges_g),
    ]))
}

fn builtin_ttest_paired(args: Vec<Value>) -> Result<Value> {
    let a = require_num_list(&args[0], "ttest_paired")?;
    let b = require_num_list(&args[1], "ttest_paired")?;
    if a.len() != b.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "ttest_paired() requires lists of equal length",
            None,
        ));
    }
    if a.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "ttest_paired() requires at least two pairs",
            None,
        ));
    }
    let options = inference_options(&args, 2, "ttest_paired", &["alternative", "confidence"])?;
    let alternative = inference_alternative(options, "ttest_paired")?;
    let confidence = inference_confidence(options, "ttest_paired")?;
    let diffs: Vec<f64> = a.iter().zip(b.iter()).map(|(x, y)| x - y).collect();
    let n = diffs.len() as f64;
    let mean_d = diffs.iter().sum::<f64>() / n;
    let var_d = diffs.iter().map(|d| (d - mean_d).powi(2)).sum::<f64>() / (n - 1.0);
    let se = (var_d / n).sqrt();
    let t = if se > 0.0 { mean_d / se } else { 0.0 };
    let df = n - 1.0;
    let p = t_p_value(t, df, &alternative);
    let (confidence_lower, confidence_upper) =
        t_confidence_interval(mean_d, se, df, &alternative, confidence);
    let effect_size = standardized_effect(mean_d, var_d.sqrt());
    Ok(make_record(vec![
        ("method", Value::Str("paired_t".into())),
        ("alternative", Value::Str(alternative)),
        ("t_statistic", Value::Float(t)),
        ("statistic", Value::Float(t)),
        ("p_value", Value::Float(p)),
        ("pvalue", Value::Float(p)),
        ("df", Value::Float(df)),
        ("mean_diff", Value::Float(mean_d)),
        ("standard_error", Value::Float(se)),
        ("confidence_level", Value::Float(confidence)),
        (
            "confidence_interval",
            interval_record(confidence_lower.clone(), confidence_upper.clone()),
        ),
        ("confidence_lower", confidence_lower),
        ("confidence_upper", confidence_upper),
        ("effect_size", effect_size.clone()),
        ("effect_size_name", Value::Str("cohens_dz".into())),
        ("cohens_dz", effect_size),
    ]))
}

fn builtin_ttest_one(args: Vec<Value>) -> Result<Value> {
    let data = require_num_list(&args[0], "ttest_one")?;
    let mu = require_num(&args[1], "ttest_one")?;
    if data.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "ttest_one() requires at least two observations",
            None,
        ));
    }
    let options = inference_options(&args, 2, "ttest_one", &["alternative", "confidence"])?;
    let alternative = inference_alternative(options, "ttest_one")?;
    let confidence = inference_confidence(options, "ttest_one")?;
    let n = data.len() as f64;
    let mean = data.iter().sum::<f64>() / n;
    let var = data.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let se = (var / n).sqrt();
    let mean_difference = mean - mu;
    let t = if se > 0.0 { mean_difference / se } else { 0.0 };
    let df = n - 1.0;
    let p = t_p_value(t, df, &alternative);
    let (confidence_lower, confidence_upper) =
        t_confidence_interval(mean_difference, se, df, &alternative, confidence);
    let effect_size = standardized_effect(mean_difference, var.sqrt());
    Ok(make_record(vec![
        ("method", Value::Str("one_sample_t".into())),
        ("alternative", Value::Str(alternative)),
        ("t_statistic", Value::Float(t)),
        ("statistic", Value::Float(t)),
        ("p_value", Value::Float(p)),
        ("pvalue", Value::Float(p)),
        ("df", Value::Float(df)),
        ("mean", Value::Float(mean)),
        ("null_mean", Value::Float(mu)),
        ("mean_diff", Value::Float(mean_difference)),
        ("standard_error", Value::Float(se)),
        ("confidence_level", Value::Float(confidence)),
        (
            "confidence_interval",
            interval_record(confidence_lower.clone(), confidence_upper.clone()),
        ),
        ("confidence_lower", confidence_lower),
        ("confidence_upper", confidence_upper),
        ("effect_size", effect_size.clone()),
        ("effect_size_name", Value::Str("cohens_d".into())),
        ("cohens_d", effect_size),
    ]))
}

fn require_numeric_groups(value: &Value, function: &str) -> Result<Vec<Vec<f64>>> {
    match value {
        Value::List(items) => {
            let mut gs: Vec<Vec<f64>> = Vec::new();
            for item in items.iter() {
                let g = match item {
                    Value::List(inner) => {
                        let mut nums = Vec::new();
                        for v in inner.iter() {
                            nums.push(to_f64(v).ok_or_else(|| {
                                BioLangError::type_error(
                                    format!("{function}() requires list of numeric lists"),
                                    None,
                                )
                            })?);
                        }
                        nums
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{function}() requires list of lists"),
                            None,
                        ))
                    }
                };
                gs.push(g);
            }
            Ok(gs)
        }
        _ => Err(BioLangError::type_error(
            format!("{function}() requires List of Lists"),
            None,
        )),
    }
}

fn float_values(values: &[f64]) -> Value {
    Value::List(
        values
            .iter()
            .map(|value| Value::Float(*value))
            .collect::<Vec<_>>()
            .into(),
    )
}

fn integer_values(values: &[usize]) -> Value {
    Value::List(
        values
            .iter()
            .map(|value| Value::Int(*value as i64))
            .collect::<Vec<_>>()
            .into(),
    )
}

fn builtin_anova(args: Vec<Value>) -> Result<Value> {
    let groups = require_numeric_groups(&args[0], "anova")?;
    let options = inference_options(&args, 1, "anova", &["variance"])?;
    let variance = options
        .and_then(|values| values.get("variance"))
        .and_then(Value::as_str)
        .unwrap_or("equal");
    let (method, res) = match variance {
        "equal" | "pooled" | "classical" => (
            "one_way_anova_equal_variance",
            bl_core::bio_core::stats_ops::anova(&groups),
        ),
        "welch" | "unequal" => (
            "welch_anova",
            bl_core::bio_core::stats_ops::welch_anova(&groups),
        ),
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "anova() variance must be 'equal' or 'welch'",
                None,
            ))
        }
    };
    let res = res.map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    Ok(make_record(vec![
        ("method", Value::Str(method.into())),
        ("f_statistic", Value::Float(res.f_statistic)),
        ("statistic", Value::Float(res.f_statistic)),
        ("p_value", Value::Float(res.p_value)),
        ("pvalue", Value::Float(res.p_value)),
        ("df_between", Value::Float(res.df_between)),
        ("df_within", Value::Float(res.df_within)),
        ("group_means", float_values(&res.group_means)),
        ("group_variances", float_values(&res.group_variances)),
        ("group_sizes", integer_values(&res.group_sizes)),
        ("ss_between", Value::Float(res.ss_between)),
        ("ss_within", Value::Float(res.ss_within)),
        ("ss_total", Value::Float(res.ss_total)),
        ("eta_squared", Value::Float(res.eta_squared)),
        ("omega_squared", Value::Float(res.omega_squared)),
        ("effect_size", Value::Float(res.omega_squared)),
        ("effect_size_name", Value::Str("omega_squared".into())),
        (
            "effect_size_scope",
            Value::Str("descriptive_raw_group_separation".into()),
        ),
    ]))
}

fn builtin_kruskal_wallis(args: Vec<Value>) -> Result<Value> {
    let groups = require_numeric_groups(&args[0], "kruskal_wallis")?;
    let res = bl_core::bio_core::stats_ops::kruskal_wallis_test(&groups)
        .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None))?;
    Ok(make_record(vec![
        ("method", Value::Str("kruskal_wallis_rank_sum".into())),
        ("h_statistic", Value::Float(res.h_statistic)),
        ("statistic", Value::Float(res.h_statistic)),
        ("p_value", Value::Float(res.p_value)),
        ("pvalue", Value::Float(res.p_value)),
        ("df", Value::Int(res.df as i64)),
        ("total_n", Value::Int(res.total_n as i64)),
        ("group_rank_sums", float_values(&res.group_ranks)),
        ("tie_correction", Value::Float(res.tie_correction)),
        ("epsilon_squared", Value::Float(res.epsilon_squared)),
        ("eta_squared_h", Value::Float(res.eta_squared_h)),
        ("effect_size", Value::Float(res.epsilon_squared)),
        ("effect_size_name", Value::Str("epsilon_squared".into())),
    ]))
}

fn builtin_tukey_hsd(args: Vec<Value>) -> Result<Value> {
    let groups = require_numeric_groups(&args[0], "tukey_hsd")?;
    let options = inference_options(&args, 1, "tukey_hsd", &["confidence"])?;
    let confidence = inference_confidence(options, "tukey_hsd")?;
    let res = bl_core::bio_core::stats_ops::tukey_hsd(&groups, confidence)
        .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None))?;
    let comparisons = res
        .comparisons
        .into_iter()
        .map(|comparison| {
            make_record(vec![
                ("group_a", Value::Int(comparison.group_a as i64)),
                ("group_b", Value::Int(comparison.group_b as i64)),
                (
                    "contrast",
                    Value::Str(format!(
                        "group_{} - group_{}",
                        comparison.group_a + 1,
                        comparison.group_b + 1
                    )),
                ),
                ("mean_difference", Value::Float(comparison.mean_difference)),
                ("standard_error", Value::Float(comparison.standard_error)),
                ("q_statistic", Value::Float(comparison.q_statistic)),
                ("p_value", Value::Float(comparison.p_value)),
                ("p_adjusted", Value::Float(comparison.p_value)),
                (
                    "confidence_lower",
                    Value::Float(comparison.confidence_lower),
                ),
                (
                    "confidence_upper",
                    Value::Float(comparison.confidence_upper),
                ),
            ])
        })
        .collect::<Vec<_>>();
    Ok(make_record(vec![
        ("method", Value::Str("tukey_kramer_hsd".into())),
        (
            "multiplicity_control",
            Value::Str("studentized_range_familywise".into()),
        ),
        ("confidence_level", Value::Float(res.confidence_level)),
        ("df_within", Value::Float(res.df_within)),
        ("mean_square_within", Value::Float(res.mean_square_within)),
        ("critical_value", Value::Float(res.critical_value)),
        ("comparisons", Value::List(comparisons.into())),
    ]))
}

fn adjusted_pairwise_p_values(p_values: &[f64], method: &str) -> Result<Vec<f64>> {
    let adjusted = match method {
        "none" => p_values.to_vec(),
        "holm" => {
            bl_core::bio_core::stats_ops::holm_bonferroni_correction(p_values).adjusted_p_values
        }
        "bonferroni" => {
            bl_core::bio_core::stats_ops::bonferroni_correction(p_values).adjusted_p_values
        }
        "bh" | "fdr" => {
            bl_core::bio_core::stats_ops::benjamini_hochberg_correction(p_values, 0.05)
                .adjusted_p_values
        }
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "pairwise_ttest() adjust must be 'holm', 'bonferroni', 'bh', or 'none'",
                None,
            ))
        }
    };
    Ok(adjusted)
}

fn builtin_pairwise_ttest(args: Vec<Value>) -> Result<Value> {
    let groups = require_numeric_groups(&args[0], "pairwise_ttest")?;
    if groups.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "pairwise_ttest() requires at least 2 groups",
            None,
        ));
    }
    let options = inference_options(
        &args,
        1,
        "pairwise_ttest",
        &["alternative", "adjust", "variance"],
    )?;
    let variance = options
        .and_then(|values| values.get("variance"))
        .and_then(Value::as_str)
        .unwrap_or("welch");
    let equal_variance = match variance {
        "welch" | "unequal" => false,
        "pooled" | "equal" | "student" => true,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "pairwise_ttest() variance must be 'welch' or 'pooled'",
                None,
            ))
        }
    };
    let adjustment = options
        .and_then(|values| values.get("adjust"))
        .and_then(Value::as_str)
        .unwrap_or("holm");
    let alternative = inference_alternative(options, "pairwise_ttest")?;
    let mut raw = Vec::new();
    let mut results = Vec::new();
    for group_a in 0..groups.len() {
        for group_b in (group_a + 1)..groups.len() {
            let result = bl_core::bio_core::stats_ops::t_test_with_variance(
                &groups[group_a],
                &groups[group_b],
                &alternative,
                equal_variance,
            )
            .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None))?;
            let p_value = t_p_value(result.statistic, result.df, &alternative);
            raw.push(p_value);
            results.push((group_a, group_b, result, p_value));
        }
    }
    let adjusted = adjusted_pairwise_p_values(&raw, adjustment)?;
    let comparisons = results
        .into_iter()
        .zip(adjusted)
        .map(|((group_a, group_b, result, p_value), p_adjusted)| {
            let mean_difference = result.mean_a - result.mean_b;
            make_record(vec![
                ("group_a", Value::Int(group_a as i64)),
                ("group_b", Value::Int(group_b as i64)),
                (
                    "contrast",
                    Value::Str(format!("group_{} - group_{}", group_a + 1, group_b + 1)),
                ),
                ("mean_difference", Value::Float(mean_difference)),
                ("standard_error", Value::Float(result.standard_error)),
                ("statistic", Value::Float(result.statistic)),
                ("df", Value::Float(result.df)),
                ("p_value", Value::Float(p_value)),
                ("p_adjusted", Value::Float(p_adjusted)),
            ])
        })
        .collect::<Vec<_>>();
    Ok(make_record(vec![
        (
            "method",
            Value::Str(if equal_variance {
                "pairwise_student_t".into()
            } else {
                "pairwise_welch_t".into()
            }),
        ),
        ("alternative", Value::Str(alternative)),
        ("adjustment", Value::Str(adjustment.into())),
        ("comparisons", Value::List(comparisons.into())),
    ]))
}

/// A contingency table from a Table value or a list of rows of numbers.
fn contingency_rows(value: &Value, who: &str) -> Result<Vec<Vec<f64>>> {
    let rows: Vec<Vec<f64>> = match value {
        Value::Matrix(m) => (0..m.nrow)
            .map(|i| (0..m.ncol).map(|j| m.get(i, j)).collect())
            .collect(),
        Value::Table(table) => table
            .rows
            .iter()
            .map(|row| row.iter().filter_map(to_f64).collect())
            .collect(),
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::List(cells) => Ok(cells.iter().filter_map(to_f64).collect::<Vec<f64>>()),
                other => Err(BioLangError::type_error(
                    format!(
                        "{who}() rows must be Lists of numbers, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "{who}() requires a Table, a Matrix or a List of rows, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    Ok(rows)
}

fn builtin_breslow_day_test(args: Vec<Value>) -> Result<Value> {
    let Value::List(items) = &args[0] else {
        return Err(BioLangError::type_error(
            format!(
                "breslow_day_test() requires a List of 2x2 tables, got {}",
                args[0].type_of()
            ),
            None,
        ));
    };
    let mut strata = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let rows = contingency_rows(item, "breslow_day_test")?;
        if rows.len() != 2 || rows.iter().any(|row| row.len() != 2) {
            return Err(BioLangError::type_error(
                format!(
                    "breslow_day_test() stratum {} must be exactly 2x2",
                    index + 1
                ),
                None,
            ));
        }
        strata.push([rows[0][0], rows[0][1], rows[1][0], rows[1][1]]);
    }
    let options = inference_options(&args, 1, "breslow_day_test", &["tarone"])?;
    let tarone = options
        .and_then(|values| values.get("tarone"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let result = bl_core::bio_core::stats_ops::breslow_day_test(&strata)
        .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None))?;
    let statistic = if tarone {
        result.tarone_statistic
    } else {
        result.breslow_day_statistic
    };
    let p_value = if tarone {
        result.tarone_p_value
    } else {
        result.breslow_day_p_value
    };
    Ok(make_record(vec![
        (
            "method",
            Value::Str(if tarone {
                "breslow_day_tarone_adjusted".into()
            } else {
                "breslow_day_unadjusted".into()
            }),
        ),
        ("statistic", Value::Float(statistic)),
        ("p_value", Value::Float(p_value)),
        ("pvalue", Value::Float(p_value)),
        ("df", Value::Int(result.df as i64)),
        ("common_odds_ratio", Value::Float(result.common_odds_ratio)),
        (
            "breslow_day_statistic",
            Value::Float(result.breslow_day_statistic),
        ),
        (
            "breslow_day_p_value",
            Value::Float(result.breslow_day_p_value),
        ),
        ("tarone_adjustment", Value::Float(result.tarone_adjustment)),
        ("tarone_statistic", Value::Float(result.tarone_statistic)),
        ("tarone_p_value", Value::Float(result.tarone_p_value)),
        (
            "expected_exposed_cases",
            Value::List(
                result
                    .expected_exposed_cases
                    .iter()
                    .map(|value| Value::Float(*value))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "variances",
            Value::List(
                result
                    .variances
                    .iter()
                    .map(|value| Value::Float(*value))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
    ]))
}

fn builtin_chi_square_contingency(args: Vec<Value>) -> Result<Value> {
    let rows = contingency_rows(&args[0], "chi_square_contingency")?;
    let options = inference_options(&args, 1, "chi_square_contingency", &["correct"])?;
    // R corrects 2x2 tables by default; `chi_square_contingency` ignores the
    // request on any other shape, because the correction is only derived there.
    let correct = options
        .and_then(|values| values.get("correct"))
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let result = bl_core::bio_core::stats_ops::chi_square_contingency(&rows, correct)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    let applied = correct && rows.len() == 2 && rows[0].len() == 2;

    let expected = Value::List(
        result
            .expected
            .iter()
            .map(|row| {
                Value::List(
                    row.iter()
                        .map(|e| Value::Float(*e))
                        .collect::<Vec<_>>()
                        .into(),
                )
            })
            .collect::<Vec<_>>()
            .into(),
    );
    Ok(make_record(vec![
        ("method", Value::Str("chi_square_independence".into())),
        ("statistic", Value::Float(result.chi_square)),
        ("chi2", Value::Float(result.chi_square)),
        ("p_value", Value::Float(result.p_value)),
        ("pvalue", Value::Float(result.p_value)),
        ("df", Value::Int(result.df as i64)),
        ("rows", Value::Int(rows.len() as i64)),
        ("columns", Value::Int(rows[0].len() as i64)),
        ("yates_correction", Value::Bool(applied)),
        ("expected", expected),
    ]))
}

fn builtin_chi_square(args: Vec<Value>) -> Result<Value> {
    let observed = require_num_list(&args[0], "chi_square")?;
    let expected = require_num_list(&args[1], "chi_square")?;
    if observed.len() != expected.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "chi_square() requires lists of equal length",
            None,
        ));
    }
    // Chi-square goodness-of-fit test.
    // All expected counts must be positive; silently skipping them would deflate the statistic.
    let mut chi2 = 0.0;
    for (o, e) in observed.iter().zip(expected.iter()) {
        if *e <= 0.0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "chi_square() all expected cell values must be positive",
                None,
            ));
        }
        chi2 += (o - e).powi(2) / e;
    }
    let df = (observed.len() - 1).max(1);
    let p_value = bl_core::bio_core::stats_ops::chi_square_sf(chi2, df);
    Ok(make_record(vec![
        ("chi2", Value::Float(chi2)),
        ("statistic", Value::Float(chi2)),
        ("p_value", Value::Float(p_value)),
        ("pvalue", Value::Float(p_value)),
        ("df", Value::Int(df as i64)),
    ]))
}

fn builtin_fisher_exact(args: Vec<Value>) -> Result<Value> {
    let mut cells = [0u64; 4];
    for (cell, value) in cells.iter_mut().zip(&args) {
        *cell = crate::arguments::whole_u64_or(Some(value), 0, "fisher_exact", "a cell count")?;
    }
    let [a, b, c, d] = cells;
    if cells.iter().any(|&cell| cell > u64::from(u32::MAX))
        || (a + b).min(a + c).min(b + d).min(c + d)
            > bl_core::bio_core::stats_ops::FISHER_TABLE_LIMIT
    {
        return Err(BioLangError::type_error(
            "fisher_exact(): the counts are too large for an exact test; chi_square() answers the same question for large counts",
            None,
        ));
    }
    let options = inference_options(&args, 4, "fisher_exact", &["confidence"])?;
    let confidence = inference_confidence(options, "fisher_exact")?;
    let table = vec![vec![a as f64, b as f64], vec![c as f64, d as f64]];
    let res = bl_core::bio_core::stats_ops::fishers_exact_test_with_confidence(&table, confidence)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    let confidence_lower = Value::Float(res.confidence_interval.0);
    let confidence_upper = Value::Float(res.confidence_interval.1);

    // Two estimators, each under its own name. `odds_ratio` stays the sample
    // cross-product it has always been; `conditional_odds_ratio` is what R's
    // `fisher.test` prints, and the exact interval belongs with it because it
    // comes from inverting the same conditional test. Reporting only one of
    // them left anyone cross-checking against R to work out which was wrong.
    let conditional = bl_core::bio_core::stats_ops::conditional_odds_ratio(a, b, c, d);
    let (exact_lower, exact_upper) =
        bl_core::bio_core::stats_ops::conditional_odds_ratio_interval(a, b, c, d, confidence);

    Ok(make_record(vec![
        ("method", Value::Str("fisher_exact_two_sided".into())),
        ("p_value", Value::Float(res.p_value)),
        ("pvalue", Value::Float(res.p_value)),
        ("odds_ratio", Value::Float(res.odds_ratio)),
        ("effect_size", Value::Float(res.odds_ratio)),
        ("effect_size_name", Value::Str("sample_odds_ratio".into())),
        (
            "odds_ratio_estimator",
            Value::Str("sample_cross_product".into()),
        ),
        ("conditional_odds_ratio", Value::Float(conditional)),
        (
            "conditional_odds_ratio_estimator",
            Value::Str("conditional_mle".into()),
        ),
        (
            "conditional_confidence_interval",
            interval_record(Value::Float(exact_lower), Value::Float(exact_upper)),
        ),
        ("conditional_confidence_lower", Value::Float(exact_lower)),
        ("conditional_confidence_upper", Value::Float(exact_upper)),
        (
            "conditional_confidence_interval_method",
            Value::Str("exact_conditional".into()),
        ),
        ("confidence_level", Value::Float(confidence)),
        (
            "confidence_interval_method",
            Value::Str("wald_log_odds".into()),
        ),
        (
            "confidence_interval",
            interval_record(confidence_lower.clone(), confidence_upper.clone()),
        ),
        ("confidence_lower", confidence_lower),
        ("confidence_upper", confidence_upper),
    ]))
}

/// Whether any value appears more than once across both groups.
///
/// The exact rank distribution assumes every value is distinct; with a tie the
/// ranks are averaged and the distribution no longer applies, which is why R
/// falls back to the normal approximation and warns.
fn has_ties(a: &[f64], b: &[f64]) -> bool {
    let mut all: Vec<f64> = a.iter().chain(b.iter()).copied().collect();
    all.sort_by(|x, y| x.order(y));
    all.windows(2).any(|pair| (pair[0] - pair[1]).abs() < 1e-10)
}

/// Whether the caller actually wrote `continuity`, rather than getting the
/// default.
fn explicit_continuity(options: Option<&RecordMap>) -> bool {
    options.is_some_and(|values| values.contains_key("continuity"))
}

fn builtin_wilcoxon(args: Vec<Value>) -> Result<Value> {
    let a = require_known_list(&args[0], "wilcoxon")?;
    let b = require_known_list(&args[1], "wilcoxon")?;
    let options = inference_options(
        &args,
        2,
        "wilcoxon",
        &["alternative", "continuity", "method"],
    )?;
    let alternative = inference_alternative(options, "wilcoxon")?;
    let method = options
        .and_then(|values| values.get("method"))
        .and_then(Value::as_str)
        .unwrap_or("auto");
    let continuity = options
        .and_then(|values| values.get("continuity"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    // R's rule, and the reason for it: the exact distribution is the right
    // answer and is only affordable for small groups, and it is not valid at
    // all once values are tied. The old default was the normal approximation
    // with no continuity correction -- the least accurate of the three
    // available here, and chosen for none of them.
    let method = if method != "auto" {
        method
    } else if explicit_continuity(options) {
        // Asking for the continuity correction is asking for the approximation
        // it corrects; the alternative is to refuse the call over a method the
        // caller never chose.
        "normal"
    } else if a.len() < 50 && b.len() < 50 && !has_ties(&a, &b) {
        "exact"
    } else {
        "normal"
    };
    let (res, method_name, used_continuity) = match method {
        "normal" | "approximate" => (
            bl_core::bio_core::stats_ops::mann_whitney_u(&a, &b, &alternative, continuity),
            "mann_whitney_normal",
            continuity,
        ),
        "exact" => {
            // Only an explicit request is an error: `continuity` now defaults
            // to true, and refusing every automatically-chosen exact test
            // because of a default nobody asked for would be absurd.
            if continuity && explicit_continuity(options) {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "wilcoxon() continuity correction applies only to method='normal'",
                    None,
                ));
            }
            (
                bl_core::bio_core::stats_ops::mann_whitney_exact_test(&a, &b, &alternative),
                "mann_whitney_exact",
                false,
            )
        }
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "wilcoxon() method must be 'auto', 'normal' or 'exact'",
                None,
            ))
        }
    };
    let res = res.map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    let rank_biserial = 2.0 * res.u_a / (res.n_a * res.n_b) as f64 - 1.0;
    Ok(make_record(vec![
        ("method", Value::Str(method_name.into())),
        ("alternative", Value::Str(alternative)),
        ("continuity_correction", Value::Bool(used_continuity)),
        ("u_statistic", Value::Float(res.statistic)),
        ("u_group_a", Value::Float(res.u_a)),
        ("statistic", Value::Float(res.statistic)),
        ("p_value", Value::Float(res.p_value)),
        ("pvalue", Value::Float(res.p_value)),
        ("effect_size", Value::Float(rank_biserial)),
        ("effect_size_name", Value::Str("rank_biserial".into())),
        ("rank_biserial", Value::Float(rank_biserial)),
    ]))
}

fn builtin_wilcoxon_paired(args: Vec<Value>) -> Result<Value> {
    let a = require_known_list(&args[0], "wilcoxon_paired")?;
    let b = require_known_list(&args[1], "wilcoxon_paired")?;
    let options = inference_options(
        &args,
        2,
        "wilcoxon_paired",
        &["alternative", "continuity", "method"],
    )?;
    let alternative = inference_alternative(options, "wilcoxon_paired")?;
    let method = options
        .and_then(|values| values.get("method"))
        .and_then(Value::as_str)
        .unwrap_or("normal");
    let exact = match method {
        "normal" | "approximate" => false,
        "exact" => true,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "wilcoxon_paired() method must be 'normal' or 'exact'",
                None,
            ))
        }
    };
    let continuity = options
        .and_then(|values| values.get("continuity"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let result = bl_core::bio_core::stats_ops::paired_wilcoxon_signed_rank_test(
        &a,
        &b,
        &alternative,
        exact,
        continuity,
    )
    .map_err(|error| BioLangError::runtime(ErrorKind::TypeError, error, None))?;
    Ok(make_record(vec![
        (
            "method",
            Value::Str(
                if exact {
                    "wilcoxon_signed_rank_exact"
                } else {
                    "wilcoxon_signed_rank_normal"
                }
                .into(),
            ),
        ),
        ("alternative", Value::Str(alternative)),
        ("continuity_correction", Value::Bool(continuity)),
        ("statistic", Value::Float(result.statistic)),
        ("v_statistic", Value::Float(result.statistic)),
        ("w_positive", Value::Float(result.w_positive)),
        ("w_negative", Value::Float(result.w_negative)),
        ("p_value", Value::Float(result.p_value)),
        ("pvalue", Value::Float(result.p_value)),
        ("n_pairs", Value::Int(result.n_pairs as i64)),
        ("n_nonzero", Value::Int(result.n_nonzero as i64)),
        ("has_ties", Value::Bool(result.has_ties)),
        (
            "has_zero_differences",
            Value::Bool(result.has_zero_differences),
        ),
        ("effect_size", Value::Float(result.rank_biserial)),
        (
            "effect_size_name",
            Value::Str("paired_rank_biserial".into()),
        ),
        ("rank_biserial", Value::Float(result.rank_biserial)),
        (
            "difference_definition",
            Value::Str("group_a_minus_group_b".into()),
        ),
    ]))
}

/// A step-up adjustment: each sorted p-value times `factor(rank, n)`, made
/// monotone from the largest down and capped at 1. Hochberg and
/// Benjamini-Yekutieli differ only in the factor.
fn step_up_adjust(p: &[f64], factor: impl Fn(usize, usize) -> f64) -> Vec<f64> {
    let n = p.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| p[a].order(&p[b]));
    let mut adjusted = vec![0.0; n];
    let mut running = f64::INFINITY;
    for rank in (1..=n).rev() {
        let index = order[rank - 1];
        running = running.min(p[index] * factor(rank, n));
        adjusted[index] = running.min(1.0);
    }
    adjusted
}

/// Hommel's adjustment, following the algorithm in R's `p.adjust`.
fn hommel_adjust(p: &[f64]) -> Vec<f64> {
    let n = p.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| p[a].order(&p[b]));
    let sorted: Vec<f64> = order.iter().map(|&i| p[i]).collect();
    let start = (0..n)
        .map(|i| n as f64 * sorted[i] / (i + 1) as f64)
        .fold(f64::INFINITY, f64::min);
    let mut q = vec![start; n];
    let mut pa = vec![start; n];
    for m in (2..n).rev() {
        let split = n - m + 1; // the first `split` sorted values are the small ones
        let q1 = (0..m - 1)
            .map(|k| m as f64 * sorted[split + k] / (k + 2) as f64)
            .fold(f64::INFINITY, f64::min);
        for i in 0..split {
            q[i] = (m as f64 * sorted[i]).min(q1);
        }
        let last_small = q[split - 1];
        for value in q.iter_mut().skip(split) {
            *value = last_small;
        }
        for i in 0..n {
            pa[i] = pa[i].max(q[i]);
        }
    }
    let mut adjusted = vec![0.0; n];
    for (rank, &index) in order.iter().enumerate() {
        adjusted[index] = pa[rank].max(sorted[rank]).min(1.0);
    }
    adjusted
}

fn builtin_p_adjust(args: Vec<Value>) -> Result<Value> {
    let given = require_num_list(&args[0], "p_adjust")?;
    // A test without an answer stays without one, and is not one of the tests
    // corrected for, as in R's p.adjust().
    let pvals: Vec<f64> = given.iter().copied().filter(|p| !p.is_nan()).collect();
    let method = require_str(&args[1], "p_adjust")?;
    let adjusted = match method {
        "bh" | "BH" | "fdr" => {
            bl_core::bio_core::stats_ops::benjamini_hochberg_correction(&pvals, 0.05)
                .adjusted_p_values
        }
        "bonferroni" => {
            bl_core::bio_core::stats_ops::bonferroni_correction(&pvals).adjusted_p_values
        }
        "holm" => {
            bl_core::bio_core::stats_ops::holm_bonferroni_correction(&pvals).adjusted_p_values
        }
        "hochberg" => step_up_adjust(&pvals, |rank, n| (n - rank + 1) as f64),
        "by" | "BY" => {
            let harmonic: f64 = (1..=pvals.len()).map(|i| 1.0 / i as f64).sum();
            step_up_adjust(&pvals, |rank, n| harmonic * n as f64 / rank as f64)
        }
        "hommel" => hommel_adjust(&pvals),
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!(
                    "p_adjust() unknown method '{method}', expected 'bh', 'by', 'bonferroni', 'holm', 'hochberg' or 'hommel'"
                ),
                None,
            ))
        }
    };
    let mut adjusted = adjusted.into_iter();
    Ok(Value::List(
        given
            .iter()
            .map(|p| match p.is_nan() {
                true => Value::Float(f64::NAN),
                false => Value::Float(adjusted.next().unwrap_or(f64::NAN)),
            })
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_normalize(args: Vec<Value>) -> Result<Value> {
    let nums = require_num_list(&args[0], "normalize")?;
    let method = require_str(&args[1], "normalize")?;
    let result = match method {
        "zscore" | "z" => {
            let n = nums.len() as f64;
            let mean = nums.iter().sum::<f64>() / n;
            let sd = (nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
            if sd == 0.0 {
                vec![0.0; nums.len()]
            } else {
                nums.iter().map(|x| (x - mean) / sd).collect()
            }
        }
        "minmax" => {
            let min = nums.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let range = max - min;
            if range == 0.0 {
                vec![0.0; nums.len()]
            } else {
                nums.iter().map(|x| (x - min) / range).collect()
            }
        }
        "quantile" => {
            if nums.len() <= 1 {
                // Single element maps to 0.0; avoids division by zero in (n-1).
                return Ok(Value::List((vec![Value::Float(0.0); nums.len()]).into()));
            }
            let mut sorted: Vec<(usize, f64)> = nums.iter().copied().enumerate().collect();
            sorted.sort_by(|a, b| a.1.order(&b.1));
            let n = nums.len() as f64;
            let mut result = vec![0.0; nums.len()];
            for (rank, &(orig_idx, _)) in sorted.iter().enumerate() {
                result[orig_idx] = rank as f64 / (n - 1.0);
            }
            result
        }
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!(
                "normalize() unknown method '{method}', expected 'zscore', 'minmax', or 'quantile'"
            ),
                None,
            ))
        }
    };
    Ok(Value::List(
        result
            .into_iter()
            .map(Value::Float)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_lm(args: Vec<Value>) -> Result<Value> {
    let references = match args.get(2) {
        None => None,
        Some(options) => {
            let options = match options {
                Value::Record(options) if matches!(&args[1], Value::Table(_)) => options,
                _ => {
                    return Err(BioLangError::type_error(
                        "lm(): the third argument is an options record for lm(formula, table), such as {reference: {group: \"control\"}}",
                        None,
                    ))
                }
            };
            let mut references = None;
            for (key, value) in options.iter() {
                match (key.as_str(), value) {
                    ("reference", Value::Record(choice)) => references = Some((**choice).clone()),
                    ("reference", other) => return Err(BioLangError::type_error(
                        format!("lm(): reference must be a record naming each column's reference category, such as {{region: \"west\"}}; got {}", other.type_of()),
                        None,
                    )),
                    _ => return Err(BioLangError::type_error(
                        format!("lm(): unknown option '{key}'; the option is reference"),
                        None,
                    )),
                }
            }
            references
        }
    };
    linear_model(&args, references.as_ref(), "lm")
}

/// lm(), and glm() with the gaussian family, which names itself in errors.
fn linear_model(args: &[Value], references: Option<&RecordMap>, func: &str) -> Result<Value> {
    // Support formula-based lm: lm(formula, table) or lm(x_list, y_list)
    match (&args[0], &args[1]) {
        (formula @ (Value::Formula(_) | Value::Str(_)), Value::Table(table)) => {
            // ~y ~ x1 + x2, or the same formula as text: "y ~ x1 + x2".
            let (response, terms) = crate::formula::read(formula, table, func)?;
            design::refuse_mixed_columns(table, &terms, func)?;
            let design = design::read(table, &response, &terms, None, references, func)?;
            let [rows_used, rows_dropped] = row_counts(design.y.len(), design.dropped);
            let names = design.names_value();
            let one_number = design.intercept
                && matches!(terms.terms.as_slice(), [term]
                    if matches!(term.as_slice(), [name] if !design::is_category(table, name)));
            if one_number {
                let x: Vec<f64> = design.x.iter().map(|row| row[0]).collect();
                let res = bl_core::bio_core::stats_ops::linear_regression(&x, &design.y)
                    .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
                return Ok(make_record(vec![
                    ("slope", Value::Float(res.slope)),
                    ("intercept", Value::Float(res.intercept)),
                    ("r_squared", Value::Float(res.r_squared)),
                    ("p_value", Value::Float(res.p_value)),
                    ("pvalue", Value::Float(res.p_value)),
                    ("std_error", Value::Float(res.std_error)),
                    ("terms", names),
                    rows_used,
                    rows_dropped,
                ]));
            }
            let res =
                bl_core::bio_core::stats_ops::linear_model(&design.y, &design.x, design.intercept)
                    .map_err(|e| {
                        BioLangError::runtime(ErrorKind::TypeError, format!("{func}(): {e}"), None)
                    })?;
            Ok(make_record(vec![
                ("terms", names),
                rows_used,
                rows_dropped,
                ("coefficients", float_list(res.coefficients.iter().copied())),
                ("std_errors", float_list(res.std_errors.iter().copied())),
                ("t_values", float_list(res.t_values.iter().copied())),
                ("p_values", float_list(res.p_values.iter().copied())),
                ("r_squared", Value::Float(res.r_squared)),
                ("adj_r_squared", Value::Float(res.adj_r_squared)),
                ("f_statistic", Value::Float(res.f_statistic)),
                ("f_p_value", Value::Float(res.f_p_value)),
                ("references", design.references),
            ]))
        }
        _ => {
            // Original behavior: lm(x_list, y_list)
            let x = require_num_list(&args[0], "lm")?;
            let y = require_num_list(&args[1], "lm")?;
            let res = bl_core::bio_core::stats_ops::linear_regression(&x, &y)
                .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
            Ok(make_record(vec![
                ("slope", Value::Float(res.slope)),
                ("intercept", Value::Float(res.intercept)),
                ("r_squared", Value::Float(res.r_squared)),
                ("p_value", Value::Float(res.p_value)),
                ("pvalue", Value::Float(res.p_value)),
                ("std_error", Value::Float(res.std_error)),
            ]))
        }
    }
}

/// One cell of a model's data: a number, a missing value, or something that
/// is neither. `nil` and NaN are missing.
fn model_cell(value: &Value) -> std::result::Result<Option<f64>, ()> {
    match value {
        Value::Nil => Ok(None),
        Value::Int(n) => Ok(Some(*n as f64)),
        Value::Float(f) if f.is_nan() => Ok(None),
        Value::Float(f) => Ok(Some(*f)),
        _ => Err(()),
    }
}

/// `rows_used` and `rows_dropped` for a fitted model's record.
pub(crate) fn row_counts(used: usize, dropped: usize) -> [(&'static str, Value); 2] {
    [
        ("rows_used", Value::Int(used as i64)),
        ("rows_dropped", Value::Int(dropped as i64)),
    ]
}

/// A matrix cell for the methods that cannot simply leave a row out. A
/// missing value is refused, where it used to be read as 0.0.
fn matrix_cell(value: &Value, func: &str) -> Result<f64> {
    match value {
        Value::Nil => Err(BioLangError::type_error(
            format!("{func}(): the data has a missing value; remove those rows or fill them in first (drop_null, fill_null)"),
            None,
        )),
        Value::Float(f) if f.is_nan() => Err(BioLangError::type_error(
            format!("{func}(): the data has a missing value (NaN); remove those rows or fill them in first"),
            None,
        )),
        other => Ok(to_f64(other).unwrap_or(0.0)),
    }
}

fn builtin_ks_test(args: Vec<Value>) -> Result<Value> {
    let s1 = require_known_list(&args[0], "ks_test")?;
    let s2 = require_known_list(&args[1], "ks_test")?;
    let res = bl_core::bio_core::stats_ops::kolmogorov_smirnov(&s1, &s2)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    Ok(make_record(vec![
        ("statistic", Value::Float(res.statistic)),
        ("pvalue", Value::Float(res.p_value)),
        ("p_value", Value::Float(res.p_value)),
        ("n1", Value::Int(res.n1 as i64)),
        ("n2", Value::Int(res.n2 as i64)),
    ]))
}

/// Whether a rank correlation was asked for its exact p-value: a third
/// argument of `{exact: true}`. The large-sample p-value is the default.
/// The `{exact, alternative}` options of `spearman()` and `kendall()`:
/// `exact` is None when not given, and `alternative` is "two.sided",
/// "greater" or "less".
fn rank_correlation_options(args: &[Value], func: &str) -> Result<(Option<bool>, String)> {
    let options = match args.get(2) {
        None | Some(Value::Nil) => return Ok((None, "two.sided".into())),
        Some(Value::Record(options) | Value::Map(options)) => options,
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() options must be a Record such as {{exact: true}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    if let Some(key) = options
        .keys()
        .find(|key| !matches!(key.as_str(), "exact" | "alternative"))
    {
        return Err(BioLangError::type_error(
            format!("{func}() has no option '{key}'; options are exact and alternative"),
            None,
        ));
    }
    let exact = match options.get("exact") {
        None | Some(Value::Nil) => None,
        Some(Value::Bool(exact)) => Some(*exact),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("{func}() exact must be true or false, got {other}"),
                None,
            ))
        }
    };
    let alternative = match options.get("alternative") {
        None | Some(Value::Nil) => "two.sided".to_string(),
        Some(Value::Str(text)) => match text.as_str() {
            "two_sided" | "two-sided" | "two.sided" => "two.sided".to_string(),
            _ => text.clone(),
        },
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() alternative must be a Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    crate::options::one_of(
        func,
        "alternative",
        &alternative,
        &["two.sided", "less", "greater"],
    )?;
    Ok((exact, alternative))
}

/// Whether a sample has a repeated value.
fn has_repeats(values: &[f64]) -> bool {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.windows(2).any(|pair| pair[0] == pair[1])
}

/// Spearman's rho. The p-value is exact (every permutation counted) for at
/// most 9 pairs without ties unless `{exact: false}`, as R's cor.test gives
/// it; otherwise the t approximation on n - 2 degrees of freedom, or with
/// `{exact: true}` R's exact/Edgeworth p-value up to 1290 pairs.
fn builtin_spearman(args: Vec<Value>) -> Result<Value> {
    let x = require_known_list(&args[0], "spearman")?;
    let y = require_known_list(&args[1], "spearman")?;
    let mut res = bl_core::bio_core::stats_ops::correlation(&x, &y, "spearman")
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    let (exact, alternative) = rank_correlation_options(&args, "spearman")?;
    let exact = exact.unwrap_or(x.len() <= 9 && !has_repeats(&x) && !has_repeats(&y));
    if exact {
        res.p_value =
            bl_core::bio_core::stats_ops::spearman_exact_p_value_alternative(&x, &y, &alternative)
                .map_err(|e| BioLangError::type_error(format!("spearman(): {e}"), None))?;
    } else if alternative != "two.sided" {
        let df = res.n as f64 - 2.0;
        let rho = res.correlation;
        let t = rho * (df / (1.0 - rho * rho)).sqrt();
        let t = if alternative == "less" { -t } else { t };
        res.p_value = bl_core::bio_core::stats_ops::students_t_sf(t, df);
    }
    Ok(make_record(vec![
        ("coefficient", Value::Float(res.correlation)),
        ("statistic", Value::Float(res.correlation)),
        ("pvalue", Value::Float(res.p_value)),
        ("p_value", Value::Float(res.p_value)),
        (
            "p_value_method",
            Value::Str(if exact { "exact" } else { "large_sample" }.into()),
        ),
        ("alternative", Value::Str(alternative)),
        ("n", Value::Int(res.n as i64)),
    ]))
}

fn builtin_kendall(args: Vec<Value>) -> Result<Value> {
    let x = require_known_list(&args[0], "kendall")?;
    let y = require_known_list(&args[1], "kendall")?;
    let (exact, alternative) = rank_correlation_options(&args, "kendall")?;
    let mut res = bl_core::bio_core::stats_ops::kendall_tau_alternative(&x, &y, &alternative)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    let exact = exact.unwrap_or(false);
    if exact {
        res.p_value =
            bl_core::bio_core::stats_ops::kendall_exact_p_value_alternative(&x, &y, &alternative)
                .map_err(|e| BioLangError::type_error(format!("kendall(): {e}"), None))?;
    }
    Ok(make_record(vec![
        (
            "p_value_method",
            Value::Str(if exact { "exact" } else { "large_sample" }.into()),
        ),
        ("coefficient", Value::Float(res.correlation)),
        ("statistic", Value::Float(res.correlation)),
        ("pvalue", Value::Float(res.p_value)),
        ("p_value", Value::Float(res.p_value)),
        ("alternative", Value::Str(alternative)),
        ("n", Value::Int(res.n as i64)),
    ]))
}

/// Whether the event happened: true or 1, or false or 0 for censored. Any
/// other number is refused: data that says 1 for censored and 2 for an event,
/// as R's examples do, would otherwise count as events throughout.
pub(crate) fn survival_event(value: &Value, func: &str) -> Result<bool> {
    match value {
        Value::Bool(happened) => Ok(*happened),
        other => match other.as_whole() {
            Some(0) => Ok(false),
            Some(1) => Ok(true),
            _ => Err(BioLangError::type_error(
                format!("{func}() events must be true or 1 for an event and false or 0 for censored, got {other}"),
                None,
            )
            .with_suggestion("recode a status of 1 and 2 first: map(status, |s| s == 2)")),
        },
    }
}

fn builtin_kaplan_meier(args: Vec<Value>) -> Result<Value> {
    let times = require_known_list(&args[0], "kaplan_meier")?;
    let Some(events_arg) = args.get(1) else {
        return Err(BioLangError::runtime(
            ErrorKind::ArityError,
            "kaplan_meier(times, events, options?) needs an events list (true or 1 for an event, false or 0 for censored); a Table goes in on its own",
            None,
        ));
    };
    let events_val = match events_arg {
        Value::List(items) => items
            .iter()
            .map(|v| survival_event(v, "kaplan_meier"))
            .collect::<Result<Vec<bool>>>()?,
        _ => {
            return Err(BioLangError::type_error(
                "kaplan_meier() events must be a List",
                None,
            ))
        }
    };
    let interval = match args.get(2) {
        None | Some(Value::Nil) => "plain".to_string(),
        Some(Value::Record(options)) => match options.get("interval") {
            None | Some(Value::Nil) => "plain".to_string(),
            Some(Value::Str(kind)) => kind.to_string(),
            Some(other) => {
                return Err(BioLangError::type_error(
                    format!(
                        "kaplan_meier() interval must be a Str, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        },
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "kaplan_meier() options must be a Record such as {{interval: \"log\"}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let res =
        bl_core::bio_core::stats_ops::kaplan_meier_with_interval(&times, &events_val, &interval)
            .map_err(|e| BioLangError::type_error(format!("kaplan_meier(): {e}"), None))?;
    Ok(make_record(vec![
        ("interval", Value::Str(interval.clone().into())),
        (
            "times",
            Value::List(
                res.times
                    .iter()
                    .map(|&t| Value::Float(t))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "survival",
            Value::List(
                res.survival
                    .iter()
                    .map(|&s| Value::Float(s))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "ci_lower",
            Value::List(
                res.ci_lower
                    .iter()
                    .map(|&c| Value::Float(c))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "ci_upper",
            Value::List(
                res.ci_upper
                    .iter()
                    .map(|&c| Value::Float(c))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "at_risk",
            Value::List(
                res.at_risk
                    .iter()
                    .map(|&n| Value::Int(n as i64))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
    ]))
}

fn builtin_cox_ph(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::stats_ops::CoxTies;
    let bad = |message: String| BioLangError::type_error(message, None);
    let mut ties = CoxTies::Breslow;
    match args.get(3) {
        None | Some(Value::Nil) => {}
        Some(Value::Record(options) | Value::Map(options)) => {
            for (name, value) in options.iter() {
                ties = match (name.as_str(), value) {
                    ("ties", Value::Str(how)) if how.as_str() == "breslow" => CoxTies::Breslow,
                    ("ties", Value::Str(how)) if how.as_str() == "efron" => CoxTies::Efron,
                    ("ties", other) => {
                        return Err(bad(format!(
                            "cox_ph() ties must be \"breslow\" or \"efron\", got {other}"
                        )))
                    }
                    (other, _) => {
                        return Err(bad(format!(
                            "cox_ph(): unknown option '{other}'; the option is ties"
                        )))
                    }
                };
            }
        }
        Some(other) => {
            return Err(bad(format!(
                "cox_ph(): options must be a Record, got {}",
                other.type_of()
            )))
        }
    }
    let times = match &args[0] {
        Value::List(items) => items,
        _ => return Err(bad("cox_ph() time must be a List".into())),
    };
    let events = match &args[1] {
        Value::List(items) => items,
        _ => return Err(bad("cox_ph() event must be a List".into())),
    };
    // covariates: Table or List of Lists, one row per subject
    let covariate_rows: Vec<Vec<Value>> = match &args[2] {
        Value::Table(t) => t.rows.to_vec(),
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::List(inner) => inner.to_vec(),
                other => vec![other.clone()],
            })
            .collect(),
        _ => return Err(bad("cox_ph() covariates must be Table or List".into())),
    };
    if times.len() != events.len() || times.len() != covariate_rows.len() {
        return Err(bad(format!(
            "cox_ph() needs one time, event and covariate row per subject; got {} times, {} events and {} covariate rows",
            times.len(),
            events.len(),
            covariate_rows.len()
        )));
    }
    // Keep the subjects with a time, an event and every covariate. A missing
    // covariate used to be fitted as 0.0.
    let mut time = Vec::new();
    let mut event_val = Vec::new();
    let mut covariates = Vec::new();
    let mut dropped = 0usize;
    for (i, row) in covariate_rows.iter().enumerate() {
        let t = model_cell(&times[i])
            .map_err(|()| bad(format!("cox_ph() time at row {} is not a number", i + 1)))?;
        let e = match &events[i] {
            Value::Nil => None,
            event => Some(survival_event(event, "cox_ph")?),
        };
        let mut values = Vec::with_capacity(row.len());
        let mut complete = t.is_some() && e.is_some();
        for (j, cell) in row.iter().enumerate() {
            match model_cell(cell) {
                Ok(Some(v)) => values.push(v),
                Ok(None) => complete = false,
                Err(()) => {
                    return Err(bad(format!(
                        "cox_ph() covariate {} at row {} holds {}, which is not a number; recode it first",
                        j + 1,
                        i + 1,
                        cell.type_of()
                    )))
                }
            }
        }
        if complete {
            time.push(t.unwrap());
            event_val.push(e.unwrap());
            covariates.push(values);
        } else {
            dropped += 1;
        }
    }
    if time.is_empty() {
        return Err(bad(
            "cox_ph(): no subject has a time, an event and every covariate".into(),
        ));
    }
    let [rows_used, rows_dropped] = row_counts(time.len(), dropped);
    let res = bl_core::bio_core::stats_ops::cox_ph(&time, &event_val, &covariates, ties)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;
    // Wald interval on the log hazard ratio, the interval R's summary prints.
    let z95 = bl_core::bio_core::stats_ops::normal_quantile(0.975);
    Ok(make_record(vec![
        (
            "coefficients",
            Value::List(
                res.coefficients
                    .iter()
                    .map(|&c| Value::Float(c))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "hazard_ratios",
            Value::List(
                res.hazard_ratios
                    .iter()
                    .map(|&h| Value::Float(h))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "pvalues",
            Value::List(
                res.p_values
                    .iter()
                    .map(|&p| Value::Float(p))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "standard_errors",
            float_list(res.standard_errors.iter().copied()),
        ),
        (
            "hazard_ratio_lower",
            float_list(
                res.coefficients
                    .iter()
                    .zip(&res.standard_errors)
                    .map(|(b, se)| (b - z95 * se).exp()),
            ),
        ),
        (
            "hazard_ratio_upper",
            float_list(
                res.coefficients
                    .iter()
                    .zip(&res.standard_errors)
                    .map(|(b, se)| (b + z95 * se).exp()),
            ),
        ),
        ("confidence_level", Value::Float(0.95)),
        ("concordance", Value::Float(res.concordance)),
        rows_used,
        rows_dropped,
    ]))
}

fn float_list(values: impl Iterator<Item = f64>) -> Value {
    Value::List(values.map(Value::Float).collect::<Vec<_>>().into())
}

fn str_to_phred(s: &str) -> Vec<u8> {
    s.bytes().map(|b| b.saturating_sub(33)).collect()
}

/// The same of every quality in a list, such as a column of a table of reads.
/// A missing one stays missing.
fn for_each_quality(
    column: &[Value],
    func: &str,
    of_one: fn(Vec<Value>) -> Result<Value>,
) -> Result<Value> {
    column
        .iter()
        .enumerate()
        .map(|(i, quality)| match quality {
            Value::Nil => Ok(Value::Nil),
            Value::Quality(_) | Value::Str(_) => of_one(vec![quality.clone()]),
            other => Err(BioLangError::type_error(
                format!(
                    "{func}(): item {i} is {}, not a quality string",
                    other.type_of()
                ),
                None,
            )),
        })
        .collect::<Result<Vec<_>>>()
        .map(|values| Value::List(values.into()))
}

fn needs_quality(func: &str, got: &Value) -> BioLangError {
    BioLangError::type_error(
        format!(
            "{func}() requires a quality string, a Quality or a list of them, got {}",
            got.type_of()
        ),
        None,
    )
}

fn builtin_mean_phred(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Quality(scores) => Ok(Value::Float(bl_core::bio_core::QualityOps::mean_phred(
            scores,
        ))),
        Value::Str(s) => {
            let scores = str_to_phred(s);
            Ok(Value::Float(bl_core::bio_core::QualityOps::mean_phred(
                &scores,
            )))
        }
        Value::List(column) => for_each_quality(column, "mean_phred", builtin_mean_phred),
        other => Err(needs_quality("mean_phred", other)),
    }
}

fn builtin_min_phred(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Quality(scores) => Ok(Value::Int(
            bl_core::bio_core::QualityOps::min_phred(scores) as i64
        )),
        Value::Str(s) => {
            let scores = str_to_phred(s);
            Ok(Value::Int(
                bl_core::bio_core::QualityOps::min_phred(&scores) as i64,
            ))
        }
        Value::List(column) => for_each_quality(column, "min_phred", builtin_min_phred),
        other => Err(needs_quality("min_phred", other)),
    }
}

/// The best base's Phred score: the counterpart of `min_phred`.
fn builtin_max_phred(args: Vec<Value>) -> Result<Value> {
    let best = |scores: &[u8]| scores.iter().copied().max().unwrap_or(0) as i64;
    match &args[0] {
        Value::Quality(scores) => Ok(Value::Int(best(scores))),
        Value::Str(s) => Ok(Value::Int(best(&str_to_phred(s)))),
        Value::List(column) => for_each_quality(column, "max_phred", builtin_max_phred),
        other => Err(needs_quality("max_phred", other)),
    }
}

fn builtin_error_rate(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Quality(scores) => Ok(Value::Float(bl_core::bio_core::QualityOps::error_rate(
            scores,
        ))),
        Value::Str(s) => {
            let scores = str_to_phred(s);
            Ok(Value::Float(bl_core::bio_core::QualityOps::error_rate(
                &scores,
            )))
        }
        Value::List(column) => for_each_quality(column, "error_rate", builtin_error_rate),
        other => Err(needs_quality("error_rate", other)),
    }
}

/// How much of a read to keep: cut where the mean of five bases falls below
/// the threshold, from the 3' end.
fn kept_bases(quality: &Value, threshold: f64) -> Option<usize> {
    let window =
        |scores: &[u8]| bl_core::bio_core::QualityOps::trim_quality_window(scores, threshold, 5);
    match quality {
        Value::Quality(scores) => Some(window(scores)),
        Value::Str(s) => Some(window(&str_to_phred(s))),
        _ => None,
    }
}

/// The first `keep` letters of a sequence or a quality.
fn first_letters(value: &Value, keep: usize) -> Option<Value> {
    let cut = |text: &str| text.get(..keep).map(str::to_string);
    let sequence = |data: &str| cut(data).map(|data| bl_core::value::BioSequence { data });
    match value {
        Value::Quality(scores) => scores.get(..keep).map(|s| Value::Quality(s.to_vec())),
        Value::Str(s) => cut(s).map(Value::Str),
        Value::DNA(s) => sequence(&s.data).map(Value::DNA),
        Value::RNA(s) => sequence(&s.data).map(Value::RNA),
        _ => None,
    }
}

/// trim_quality(quality, threshold) gives the quality that is left. Of a read
/// it trims the sequence and the quality together, and of a table of reads
/// every row.
fn builtin_trim_quality(args: Vec<Value>) -> Result<Value> {
    let func = "trim_quality";
    let threshold = require_num(&args[1], func)?;
    let trimmed_read = |read: &RecordMap, which: &dyn Fn() -> String| -> Result<RecordMap> {
        let fail =
            |what: String| BioLangError::type_error(format!("{func}(): {} {what}", which()), None);
        let field = |name: &str| read.get(name).ok_or_else(|| fail(format!("has no {name}")));
        let (seq, quality) = (field("seq")?, field("quality")?);
        let keep = kept_bases(quality, threshold)
            .ok_or_else(|| fail(format!("has a quality that is {}", quality.type_of())))?;
        let mut read = read.clone();
        let seq = first_letters(seq, keep)
            .ok_or_else(|| fail("has a sequence shorter than its quality".to_string()))?;
        read.insert("seq".to_string(), seq);
        read.insert(
            "quality".to_string(),
            first_letters(quality, keep).unwrap_or(Value::Nil),
        );
        if read.contains_key("length") {
            read.insert("length".to_string(), Value::Int(keep as i64));
        }
        Ok(read)
    };
    match &args[0] {
        Value::Record(read) => Ok(Value::Record(
            trimmed_read(read, &|| "the read".to_string())?.into(),
        )),
        Value::Table(table) => {
            let mut rows = bl_core::memory::list(table.rows.len())?;
            for i in 0..table.rows.len() {
                let read = trimmed_read(&table.row_to_record(i), &|| format!("row {}", i + 1))?;
                rows.push(
                    table
                        .columns
                        .iter()
                        .map(|column| read.get(column).cloned().unwrap_or(Value::Nil))
                        .collect(),
                );
            }
            Ok(Value::Table(Table::new(table.columns.clone(), rows)))
        }
        quality => match kept_bases(quality, threshold) {
            Some(keep) => Ok(first_letters(quality, keep).unwrap_or(Value::Nil)),
            None => Err(BioLangError::type_error(
                format!(
                    "{func}() requires a quality string, a read or a table of reads, got {}",
                    quality.type_of()
                ),
                None,
            )),
        },
    }
}

// ── GLM (Generalized Linear Model) ─────────────────────────────────────────

fn builtin_glm(args: Vec<Value>) -> Result<Value> {
    // glm(formula, table), glm(formula, table, family) or
    // glm(formula, table, {family, exposure, offset, conf_level})
    let bad = |message: String| BioLangError::runtime(ErrorKind::TypeError, message, None);
    let mut family = "binomial".to_string();
    let mut exposure: Option<(String, bool)> = None; // (column, take its log)
    let mut conf_level = 0.95;
    let mut references: Option<RecordMap> = None;
    match args.get(2) {
        None => {}
        Some(Value::Str(s)) => family = s.as_str().to_string(),
        Some(Value::Record(options)) => {
            for (key, value) in options.iter() {
                match (key.as_str(), value) {
                    ("family", Value::Str(s)) => family = s.as_str().to_string(),
                    ("exposure" | "offset", Value::Str(column)) => {
                        if exposure.is_some() {
                            return Err(bad(
                                "glm(): give exposure or offset, not both; exposure is the amount of follow-up and offset is its log".into(),
                            ));
                        }
                        exposure = Some((column.as_str().to_string(), key == "exposure"));
                    }
                    ("conf_level", Value::Float(level)) if *level > 0.0 && *level < 1.0 => {
                        conf_level = *level
                    }
                    ("reference", Value::Record(choice)) => references = Some((**choice).clone()),
                    ("reference", other) => {
                        return Err(bad(format!(
                            "glm(): reference must be a record naming each column's reference category, such as {{region: \"west\"}}; got {}",
                            other.type_of()
                        )))
                    }
                    ("family" | "exposure" | "offset", other) => {
                        return Err(bad(format!(
                            "glm(): option {key} must be Str, got {}",
                            other.type_of()
                        )))
                    }
                    ("conf_level", _) => {
                        return Err(bad("glm(): conf_level must be a number between 0 and 1, such as 0.95".into()))
                    }
                    // A misspelled `family` used to be ignored, and the
                    // default is binomial: a count model became a logistic one.
                    _ => {
                        return Err(bad(format!(
                            "glm(): unknown option '{key}'; the options are family, exposure, offset, reference and conf_level"
                        )))
                    }
                }
            }
        }
        Some(other) => {
            return Err(bad(format!(
                "glm(): the third argument must be a family name or an options record, got {}",
                other.type_of()
            )))
        }
    }

    let (table, (response_col, terms)) = match (&args[0], &args[1]) {
        // "y ~ x1 + x2" as text is what a reader coming from R types first.
        (formula @ (Value::Formula(_) | Value::Str(_)), Value::Table(t)) => {
            (t, crate::formula::read(formula, t, "glm")?)
        }
        _ => {
            return Err(BioLangError::type_error(
                format!(
                    "glm() requires (formula, Table), got ({}, {}); write the formula as ~y ~ x or \"y ~ x\"",
                    args[0].type_of(),
                    args[1].type_of()
                ),
                None,
            ))
        }
    };
    if matches!(family.as_str(), "gaussian" | "linear") {
        if exposure.is_some() {
            return Err(bad(
                "glm(): exposure and offset are for count models, not the gaussian family".into(),
            ));
        }
        // The same record as the other families, so code written for one
        // reads the other; lm() gives the least-squares record.
        return glm_model(
            table,
            &response_col,
            &terms,
            None,
            references.as_ref(),
            crate::glm_fit::Family::Gaussian,
            conf_level,
        );
    }
    let model_family = match family.as_str() {
        "binomial" | "logistic" => Some(crate::glm_fit::Family::Binomial),
        "poisson" => Some(crate::glm_fit::Family::Poisson),
        "quasipoisson" | "quasi_poisson" => Some(crate::glm_fit::Family::QuasiPoisson),
        "negative_binomial" | "negbin" | "nb" => Some(crate::glm_fit::Family::NegativeBinomial),
        _ => None,
    };
    match model_family {
        Some(crate::glm_fit::Family::Binomial) if exposure.is_some() => Err(bad(
            "glm(): exposure and offset are for count models (poisson, quasipoisson, negative_binomial), not family 'binomial'".into(),
        )),
        Some(model_family) => glm_model(
            table,
            &response_col,
            &terms,
            exposure,
            references.as_ref(),
            model_family,
            conf_level,
        ),
        None => Err(bad(format!(
            "glm() unknown family '{family}'. Supported: binomial, gaussian, poisson, quasipoisson, negative_binomial"
        ))),
    }
}

/// The key a cell has as a category: its text, or its number as text.
pub(crate) fn category_key(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => Some(text.as_str().to_string()),
        Value::Int(n) => Some(n.to_string()),
        Value::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => Some(format!("{}", *f as i64)),
        Value::Float(f) => Some(f.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(crate) fn numeric_cell(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Float(f) => Some(*f),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// The families of `glm()` other than the normal one: logistic regression,
/// and Poisson, quasi-Poisson and negative binomial models with the
/// follow-up as an offset when one is named.
fn glm_model(
    table: &Table,
    response: &str,
    terms: &crate::formula::TermSet,
    exposure: Option<(String, bool)>,
    references: Option<&RecordMap>,
    family: crate::glm_fit::Family,
    conf_level: f64,
) -> Result<Value> {
    let bad = |message: String| BioLangError::runtime(ErrorKind::TypeError, message, None);
    if let Some((column, _)) = &exposure {
        let predicts = |name: &String| design::source(name).0 == column;
        if terms.terms.iter().flatten().any(predicts) || column == response {
            return Err(bad(format!(
                "glm(): '{column}' is in the formula and is also the exposure; it can be only one"
            )));
        }
    }
    let design = design::read(
        table,
        response,
        terms,
        exposure.as_ref().map(|(column, _)| column.as_str()),
        references,
        "glm",
    )?;
    let offset = match &exposure {
        None => None,
        Some((column, take_log)) => Some(
            design
                .extra
                .iter()
                .map(|&value| {
                    if !*take_log {
                        Ok(value)
                    } else if value <= 0.0 {
                        Err(bad(format!(
                            "glm(): exposure '{column}' must be positive; it holds {value}"
                        )))
                    } else {
                        Ok(value.ln())
                    }
                })
                .collect::<Result<Vec<f64>>>()?,
        ),
    };
    let fit = crate::glm_fit::fit(
        &design.y,
        &design.x,
        design.intercept,
        offset.as_deref(),
        family,
        conf_level,
    )
    .map_err(|message| bad(format!("glm(): {message}")))?;
    let optional = |value: Option<f64>| value.map_or(Value::Nil, Value::Float);
    let ratio_names = match family {
        crate::glm_fit::Family::Binomial => ["odds_ratios", "odds_ratio_lower", "odds_ratio_upper"],
        // Nothing is exponentiated: the interval is for the coefficients.
        crate::glm_fit::Family::Gaussian => ["", "conf_lower", "conf_upper"],
        _ => ["rate_ratios", "rate_ratio_lower", "rate_ratio_upper"],
    };
    let [rows_used, rows_dropped] = row_counts(design.y.len(), design.dropped);
    let warnings = fit
        .warnings
        .iter()
        .map(|w| Value::Str(w.as_str().into()))
        .collect::<Vec<_>>();
    let mut fields = vec![
        ("terms", design.names_value()),
        ("coefficients", float_list(fit.coefficients.iter().copied())),
        (
            "standard_errors",
            float_list(fit.standard_errors.iter().copied()),
        ),
        ("statistics", float_list(fit.statistics.iter().copied())),
        ("p_values", float_list(fit.p_values.iter().copied())),
        (ratio_names[0], float_list(fit.ratios.iter().copied())),
        (ratio_names[1], float_list(fit.ratio_lower.iter().copied())),
        (ratio_names[2], float_list(fit.ratio_upper.iter().copied())),
        ("conf_level", Value::Float(conf_level)),
        ("deviance", Value::Float(fit.deviance)),
        ("null_deviance", Value::Float(fit.null_deviance)),
        ("log_likelihood", optional(fit.log_likelihood)),
        ("aic", optional(fit.aic)),
        ("dispersion", Value::Float(fit.dispersion)),
        ("df_residual", Value::Int(fit.df_residual as i64)),
        ("converged", Value::Bool(fit.converged)),
        ("iterations", Value::Int(fit.iterations as i64)),
        ("warnings", Value::List(warnings.into())),
        ("family", Value::Str(family.name().into())),
        ("references", design.references),
        rows_used,
        rows_dropped,
    ];
    if family == crate::glm_fit::Family::Gaussian {
        fields.retain(|(name, _)| !name.is_empty());
        // R's summary.lm figures, which a normal model also has.
        let r_squared = 1.0 - fit.deviance / fit.null_deviance;
        fields.push(("r_squared", Value::Float(r_squared)));
    }
    if let Some((theta, theta_se)) = fit.theta {
        fields.push(("theta", Value::Float(theta)));
        fields.push(("theta_se", Value::Float(theta_se)));
    }
    Ok(make_record(fields))
}

/// Multi-predictor logistic regression via IRLS.
/// Returns (coefficients, p_values, log_likelihood, aic).
/// Outcome of an IRLS generalized-linear fit.
///
/// `converged` says whether the largest coefficient update fell below the
/// tolerance before the iteration cap was reached. IRLS previously returned
/// the final iterate either way, so a fit that had not settled was
/// indistinguishable from one that had; R's `glm()` warns in that situation
/// and sets `$converged`, and callers here surface the same fact rather than
/// presenting an unconverged fit as final.
pub(crate) struct GlmFit {
    pub(crate) coefficients: Vec<f64>,
    pub(crate) p_values: Vec<f64>,
    pub(crate) aic: f64,
    pub(crate) converged: bool,
    pub(crate) iterations: usize,
}

/// Maximum IRLS iterations before a fit is reported as not converged.
const GLM_MAX_ITERATIONS: usize = 50;

/// Convergence tolerance on the largest absolute coefficient change.
const GLM_TOLERANCE: f64 = 1e-8;

pub(crate) fn logistic_regression_multi(
    y: &[f64],
    x: &[Vec<f64>],
) -> std::result::Result<GlmFit, String> {
    let n = y.len();
    if n < 2 || x.is_empty() || x[0].is_empty() {
        return Err("insufficient data".into());
    }
    let p = x[0].len() + 1; // +1 for intercept

    // Build design matrix with intercept
    let mut beta = vec![0.0; p];
    let max_iter = GLM_MAX_ITERATIONS;
    let mut converged = false;
    let mut iterations = 0usize;

    for iteration in 0..max_iter {
        iterations = iteration + 1;
        let mut mu: Vec<f64> = Vec::with_capacity(n);
        for i in 0..n {
            let eta = beta[0]
                + x[i]
                    .iter()
                    .zip(&beta[1..])
                    .map(|(xi, bi)| xi * bi)
                    .sum::<f64>();
            mu.push(1.0 / (1.0 + (-eta).exp()));
        }

        // Weights W = mu * (1 - mu)
        let w: Vec<f64> = mu
            .iter()
            .map(|&m| {
                let v = m * (1.0 - m);
                if v < 1e-10 {
                    1e-10
                } else {
                    v
                }
            })
            .collect();

        // Working response z = eta + (y - mu) / w
        let z: Vec<f64> = (0..n)
            .map(|i| {
                let eta = beta[0]
                    + x[i]
                        .iter()
                        .zip(&beta[1..])
                        .map(|(xi, bi)| xi * bi)
                        .sum::<f64>();
                eta + (y[i] - mu[i]) / w[i]
            })
            .collect();

        // Weighted least squares: (X'WX)^-1 X'Wz
        let mut xtwx = vec![vec![0.0; p]; p];
        let mut xtwz = vec![0.0; p];

        for i in 0..n {
            let xi = std::iter::once(1.0)
                .chain(x[i].iter().copied())
                .collect::<Vec<_>>();
            for j in 0..p {
                xtwz[j] += xi[j] * w[i] * z[i];
                for k in 0..p {
                    xtwx[j][k] += xi[j] * w[i] * xi[k];
                }
            }
        }

        let new_beta = solve_linear_system(&xtwx, &xtwz).ok_or("singular matrix in GLM")?;
        let max_change: f64 = beta
            .iter()
            .zip(&new_beta)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        beta = new_beta;
        if max_change < GLM_TOLERANCE {
            converged = true;
            break;
        }
    }

    // Log-likelihood
    let ll: f64 = (0..n)
        .map(|i| {
            let eta = beta[0]
                + x[i]
                    .iter()
                    .zip(&beta[1..])
                    .map(|(xi, bi)| xi * bi)
                    .sum::<f64>();
            let mu = 1.0 / (1.0 + (-eta).exp());
            let mu = mu.clamp(1e-15, 1.0 - 1e-15);
            y[i] * mu.ln() + (1.0 - y[i]) * (1.0 - mu).ln()
        })
        .sum();

    let aic = -2.0 * ll + 2.0 * p as f64;

    // Approximate p-values from Wald test (using diagonal of (X'WX)^-1)
    let mut mu: Vec<f64> = Vec::with_capacity(n);
    for i in 0..n {
        let eta = beta[0]
            + x[i]
                .iter()
                .zip(&beta[1..])
                .map(|(xi, bi)| xi * bi)
                .sum::<f64>();
        mu.push(1.0 / (1.0 + (-eta).exp()));
    }
    let w: Vec<f64> = mu
        .iter()
        .map(|&m| {
            let v = m * (1.0 - m);
            if v < 1e-10 {
                1e-10
            } else {
                v
            }
        })
        .collect();
    let mut xtwx = vec![vec![0.0; p]; p];
    for i in 0..n {
        let xi = std::iter::once(1.0)
            .chain(x[i].iter().copied())
            .collect::<Vec<_>>();
        for j in 0..p {
            for k in 0..p {
                xtwx[j][k] += xi[j] * w[i] * xi[k];
            }
        }
    }
    let inv = invert_matrix(&xtwx).unwrap_or_else(|| vec![vec![0.0; p]; p]);
    let p_values: Vec<f64> = (0..p)
        .map(|j| {
            let se = inv[j][j].abs().sqrt();
            if se > 0.0 {
                let z = beta[j] / se;
                2.0 * bl_core::bio_core::stats_ops::normal_sf(z.abs())
            } else {
                1.0
            }
        })
        .collect();

    Ok(GlmFit {
        coefficients: beta,
        p_values,
        aic,
        converged,
        iterations,
    })
}

/// Poisson regression via IRLS.
pub(crate) fn poisson_regression(y: &[f64], x: &[Vec<f64>]) -> std::result::Result<GlmFit, String> {
    let n = y.len();
    if n < 2 || x.is_empty() || x[0].is_empty() {
        return Err("insufficient data".into());
    }
    let p = x[0].len() + 1;

    let mut beta = vec![0.0; p];
    beta[0] = y.iter().map(|&yi| (yi.max(0.01)).ln()).sum::<f64>() / n as f64;
    let mut converged = false;
    let mut iterations = 0usize;

    for iteration in 0..GLM_MAX_ITERATIONS {
        iterations = iteration + 1;
        let mu: Vec<f64> = (0..n)
            .map(|i| {
                let eta = beta[0]
                    + x[i]
                        .iter()
                        .zip(&beta[1..])
                        .map(|(xi, bi)| xi * bi)
                        .sum::<f64>();
                eta.exp().min(1e10)
            })
            .collect();

        let z: Vec<f64> = (0..n)
            .map(|i| {
                let eta = beta[0]
                    + x[i]
                        .iter()
                        .zip(&beta[1..])
                        .map(|(xi, bi)| xi * bi)
                        .sum::<f64>();
                eta + (y[i] - mu[i]) / mu[i].max(1e-10)
            })
            .collect();

        let mut xtwx = vec![vec![0.0; p]; p];
        let mut xtwz = vec![0.0; p];
        for i in 0..n {
            let xi = std::iter::once(1.0)
                .chain(x[i].iter().copied())
                .collect::<Vec<_>>();
            let w = mu[i].max(1e-10);
            for j in 0..p {
                xtwz[j] += xi[j] * w * z[i];
                for k in 0..p {
                    xtwx[j][k] += xi[j] * w * xi[k];
                }
            }
        }

        let new_beta = solve_linear_system(&xtwx, &xtwz).ok_or("singular matrix in Poisson GLM")?;
        let max_change: f64 = beta
            .iter()
            .zip(&new_beta)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        beta = new_beta;
        if max_change < GLM_TOLERANCE {
            converged = true;
            break;
        }
    }

    // Log-likelihood for AIC
    let ll: f64 = (0..n)
        .map(|i| {
            let eta = beta[0]
                + x[i]
                    .iter()
                    .zip(&beta[1..])
                    .map(|(xi, bi)| xi * bi)
                    .sum::<f64>();
            let mu = eta.exp().max(1e-15);
            // The full Poisson log likelihood, log(y!) included. Without it
            // the AIC is not on the scale of any other model's.
            y[i] * mu.ln() - mu - bl_core::bio_core::stats_ops::ln_gamma(y[i] + 1.0)
        })
        .sum();
    let aic = -2.0 * ll + 2.0 * p as f64;

    // P-values
    let mu: Vec<f64> = (0..n)
        .map(|i| {
            let eta = beta[0]
                + x[i]
                    .iter()
                    .zip(&beta[1..])
                    .map(|(xi, bi)| xi * bi)
                    .sum::<f64>();
            eta.exp().max(1e-10)
        })
        .collect();
    let mut xtwx = vec![vec![0.0; p]; p];
    for i in 0..n {
        let xi = std::iter::once(1.0)
            .chain(x[i].iter().copied())
            .collect::<Vec<_>>();
        for j in 0..p {
            for k in 0..p {
                xtwx[j][k] += xi[j] * mu[i] * xi[k];
            }
        }
    }
    let inv = invert_matrix(&xtwx).unwrap_or_else(|| vec![vec![0.0; p]; p]);
    let p_values: Vec<f64> = (0..p)
        .map(|j| {
            let se = inv[j][j].abs().sqrt();
            if se > 0.0 {
                let z = beta[j] / se;
                2.0 * bl_core::bio_core::stats_ops::normal_sf(z.abs())
            } else {
                1.0
            }
        })
        .collect();

    Ok(GlmFit {
        coefficients: beta,
        p_values,
        aic,
        converged,
        iterations,
    })
}

/// Solve Ax = b via Gaussian elimination with partial pivoting.
fn solve_linear_system(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = a.len();
    let mut aug: Vec<Vec<f64>> = a
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut r = row.clone();
            r.push(b[i]);
            r
        })
        .collect();

    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| aug[i][col].abs().order(&aug[j][col].abs()))?;
        aug.swap(col, pivot);
        if aug[col][col].abs() < 1e-15 {
            return None;
        }
        let div = aug[col][col];
        for j in col..=n {
            aug[col][j] /= div;
        }
        for i in 0..n {
            if i == col {
                continue;
            }
            let factor = aug[i][col];
            for j in col..=n {
                aug[i][j] -= factor * aug[col][j];
            }
        }
    }

    Some(aug.iter().map(|row| row[n]).collect())
}

/// Invert a square matrix via Gauss-Jordan elimination.
fn invert_matrix(a: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    let mut aug: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let mut row = a[i].clone();
            row.extend((0..n).map(|j| if i == j { 1.0 } else { 0.0 }));
            row
        })
        .collect();

    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| aug[i][col].abs().order(&aug[j][col].abs()))?;
        aug.swap(col, pivot);
        if aug[col][col].abs() < 1e-15 {
            return None;
        }
        let div = aug[col][col];
        for j in 0..2 * n {
            aug[col][j] /= div;
        }
        for i in 0..n {
            if i == col {
                continue;
            }
            let factor = aug[i][col];
            for j in 0..2 * n {
                aug[i][j] -= factor * aug[col][j];
            }
        }
    }

    Some(aug.iter().map(|row| row[n..].to_vec()).collect())
}

// ── K-Means Builtin ─────────────────────────────────────────────────────────

fn builtin_kmeans(args: Vec<Value>) -> Result<Value> {
    let k = bl_core::bio_rows::whole_number(&args[1], "kmeans")?;
    let max_iter = if args.len() >= 3 {
        bl_core::bio_rows::whole_number(&args[2], "kmeans")?
    } else {
        100
    };

    // Accept Table or Matrix
    let data: Vec<Vec<f64>> = match &args[0] {
        Value::Table(t) => {
            // Use all numeric columns
            let numeric_cols: Vec<usize> = (0..t.columns.len())
                .filter(|&ci| {
                    t.rows
                        .iter()
                        .any(|r| matches!(&r[ci], Value::Int(_) | Value::Float(_)))
                })
                .collect();
            if numeric_cols.is_empty() {
                return Err(BioLangError::type_error(
                    "kmeans() table has no numeric columns",
                    None,
                ));
            }
            t.rows
                .iter()
                .map(|row| {
                    numeric_cols
                        .iter()
                        .map(|&ci| matrix_cell(&row[ci], "kmeans"))
                        .collect::<Result<Vec<f64>>>()
                })
                .collect::<Result<Vec<_>>>()?
        }
        Value::Matrix(m) => (0..m.nrow).map(|i| m.row(i)).collect(),
        Value::List(items) => {
            // List of lists
            items
                .iter()
                .map(|v| match v {
                    Value::List(inner) => inner
                        .iter()
                        .map(|x| matrix_cell(x, "kmeans"))
                        .collect::<Result<Vec<f64>>>(),
                    _ => Ok(vec![matrix_cell(v, "kmeans")?]),
                })
                .collect::<Result<Vec<_>>>()?
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "kmeans() requires Table, Matrix, or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let res = bl_core::bio_core::stats_ops::kmeans(&data, k, max_iter)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, e, None))?;

    let centroid_cols: Vec<String> = (0..res.centroids.first().map(|c| c.len()).unwrap_or(0))
        .map(|i| format!("dim_{}", i + 1))
        .collect();
    let centroid_rows: Vec<Vec<Value>> = res
        .centroids
        .iter()
        .map(|c| c.iter().map(|&v| Value::Float(v)).collect())
        .collect();

    Ok(make_record(vec![
        (
            "clusters",
            Value::List(
                res.clusters
                    .into_iter()
                    .map(|c| Value::Int(c as i64))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        (
            "centroids",
            Value::Table(bl_core::value::Table::new(centroid_cols, centroid_rows)),
        ),
        ("iterations", Value::Int(res.iterations as i64)),
        ("inertia", Value::Float(res.inertia)),
    ]))
}

// ── Distribution Functions ──────────────────────────────────────────────────

fn builtin_dnorm(args: Vec<Value>) -> Result<Value> {
    let x = require_num(&args[0], "dnorm")?;
    let mean = crate::arguments::number_or(args.get(1), 0.0, "dnorm", "mean")?;
    let sd = crate::arguments::number_or(args.get(2), 1.0, "dnorm", "sd")?;
    if sd <= 0.0 {
        return Err(BioLangError::type_error(
            "dnorm() sd must be positive",
            None,
        ));
    }
    let z = (x - mean) / sd;
    Ok(Value::Float(
        bl_core::bio_core::stats_ops::normal_pdf(z) / sd,
    ))
}

fn builtin_pnorm(args: Vec<Value>) -> Result<Value> {
    let x = require_num(&args[0], "pnorm")?;
    let mean = crate::arguments::number_or(args.get(1), 0.0, "pnorm", "mean")?;
    let sd = crate::arguments::number_or(args.get(2), 1.0, "pnorm", "sd")?;
    if sd <= 0.0 {
        return Err(BioLangError::type_error(
            "pnorm() sd must be positive",
            None,
        ));
    }
    let z = (x - mean) / sd;
    Ok(Value::Float(bl_core::bio_core::stats_ops::normal_cdf(z)))
}

fn builtin_qnorm(args: Vec<Value>) -> Result<Value> {
    let p = require_num(&args[0], "qnorm")?;
    let mean = crate::arguments::number_or(args.get(1), 0.0, "qnorm", "mean")?;
    let sd = crate::arguments::number_or(args.get(2), 1.0, "qnorm", "sd")?;
    if sd <= 0.0 {
        return Err(BioLangError::type_error(
            "qnorm() sd must be positive",
            None,
        ));
    }
    if p <= 0.0 || p >= 1.0 {
        return Err(BioLangError::type_error(
            "qnorm() p must be in (0, 1)",
            None,
        ));
    }
    Ok(Value::Float(
        bl_core::bio_core::stats_ops::normal_quantile(p) * sd + mean,
    ))
}

/// `pt(t, df)`: the probability that a Student's t variable with `df` degrees
/// of freedom is at most `t`.
fn builtin_pt(args: Vec<Value>) -> Result<Value> {
    let t = require_num(&args[0], "pt")?;
    let df = require_num(&args[1], "pt")?;
    if !(df > 0.0) {
        return Err(BioLangError::type_error(
            "pt() degrees of freedom must be positive",
            None,
        ));
    }
    Ok(Value::Float(bl_core::bio_core::stats_ops::students_t_cdf(
        t, df,
    )))
}

/// `qt(p, df)`: the value a Student's t variable with `df` degrees of freedom
/// falls below with probability `p`. `qt(0.975, n - 1)` is the multiplier for
/// a 95% interval for a mean, where 1.96 is only right for large samples.
fn builtin_qt(args: Vec<Value>) -> Result<Value> {
    let p = require_num(&args[0], "qt")?;
    let df = require_num(&args[1], "qt")?;
    if !(df > 0.0) {
        return Err(BioLangError::type_error(
            "qt() degrees of freedom must be positive",
            None,
        ));
    }
    if p <= 0.0 || p >= 1.0 {
        return Err(BioLangError::type_error("qt() p must be in (0, 1)", None));
    }
    Ok(Value::Float(
        bl_core::bio_core::stats_ops::students_t_quantile(p, df),
    ))
}

/// A count a discrete distribution is evaluated at; `None` below zero, where
/// it has no probability.
fn evaluated_count(value: &Value, func: &str) -> Result<Option<u64>> {
    Ok(u64::try_from(require_int(value, func)?).ok())
}

/// The trials and the probability of a binomial distribution.
fn binomial_shape(args: &[Value], func: &str) -> Result<(u64, f64)> {
    let n = crate::arguments::whole_u64_or(Some(&args[1]), 0, func, "the number of trials")?;
    Ok((n, probability_of(&args[2], func)?))
}

fn probability_of(value: &Value, func: &str) -> Result<f64> {
    let p = require_num(value, func)?;
    if (0.0..=1.0).contains(&p) {
        return Ok(p);
    }
    Err(BioLangError::type_error(
        format!("{func}(): prob must lie between 0 and 1, got {p}"),
        None,
    ))
}

fn poisson_mean(value: &Value, func: &str) -> Result<f64> {
    let lambda = require_num(value, func)?;
    if lambda >= 0.0 && lambda.is_finite() {
        return Ok(lambda);
    }
    Err(BioLangError::type_error(
        format!("{func}(): lambda must be zero or more, got {lambda}"),
        None,
    ))
}

fn builtin_dbinom(args: Vec<Value>) -> Result<Value> {
    let k = evaluated_count(&args[0], "dbinom")?;
    let (n, p) = binomial_shape(&args, "dbinom")?;
    Ok(Value::Float(k.map_or(0.0, |k| {
        bl_core::bio_core::stats_ops::binomial_pmf(k, n, p)
    })))
}

fn builtin_pbinom(args: Vec<Value>) -> Result<Value> {
    let k = evaluated_count(&args[0], "pbinom")?;
    let (n, p) = binomial_shape(&args, "pbinom")?;
    Ok(Value::Float(k.map_or(0.0, |k| {
        bl_core::bio_core::stats_ops::binom_cdf(k, n, p)
    })))
}

fn builtin_dpois(args: Vec<Value>) -> Result<Value> {
    let k = evaluated_count(&args[0], "dpois")?;
    let lambda = poisson_mean(&args[1], "dpois")?;
    Ok(Value::Float(k.map_or(0.0, |k| {
        bl_core::bio_core::stats_ops::poisson_pmf_exact(k, lambda)
    })))
}

fn builtin_ppois(args: Vec<Value>) -> Result<Value> {
    let k = evaluated_count(&args[0], "ppois")?;
    let lambda = poisson_mean(&args[1], "ppois")?;
    Ok(Value::Float(k.map_or(0.0, |k| {
        bl_core::bio_core::stats_ops::poisson_cdf_exact(k, lambda)
    })))
}

fn builtin_dunif(args: Vec<Value>) -> Result<Value> {
    let x = require_num(&args[0], "dunif")?;
    let a = crate::arguments::number_or(args.get(1), 0.0, "dunif", "a")?;
    let b = crate::arguments::number_or(args.get(2), 1.0, "dunif", "b")?;
    Ok(Value::Float(bl_core::bio_core::stats_ops::uniform_pdf(
        x, a, b,
    )))
}

fn builtin_punif(args: Vec<Value>) -> Result<Value> {
    let x = require_num(&args[0], "punif")?;
    let a = crate::arguments::number_or(args.get(1), 0.0, "punif", "a")?;
    let b = crate::arguments::number_or(args.get(2), 1.0, "punif", "b")?;
    Ok(Value::Float(bl_core::bio_core::stats_ops::uniform_cdf(
        x, a, b,
    )))
}

fn builtin_dexp(args: Vec<Value>) -> Result<Value> {
    let x = require_num(&args[0], "dexp")?;
    let rate = crate::arguments::number_or(args.get(1), 1.0, "dexp", "rate")?;
    Ok(Value::Float(bl_core::bio_core::stats_ops::exponential_pdf(
        x, rate,
    )))
}

fn builtin_pexp(args: Vec<Value>) -> Result<Value> {
    let x = require_num(&args[0], "pexp")?;
    let rate = crate::arguments::number_or(args.get(1), 1.0, "pexp", "rate")?;
    Ok(Value::Float(bl_core::bio_core::stats_ops::exponential_cdf(
        x, rate,
    )))
}

// ── Random Variate Generators ───────────────────────────────────────────────

fn builtin_rnorm(args: Vec<Value>) -> Result<Value> {
    let n = crate::arguments::draws(&args[0], "rnorm")?;
    let mean = crate::arguments::number_or(args.get(1), 0.0, "rnorm", "mean")?;
    let sd = crate::arguments::number_or(args.get(2), 1.0, "rnorm", "sd")?;
    if sd <= 0.0 {
        return Err(BioLangError::type_error(
            "rnorm() sd must be positive",
            None,
        ));
    }
    // Box-Muller transform using the existing xorshift64 RNG
    let mut result = Vec::with_capacity(n);
    for _ in 0..n {
        let u1: f64 = xorshift_f64();
        let u2: f64 = xorshift_f64();
        let z = (-2.0 * u1.max(1e-15).ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        result.push(Value::Float(z * sd + mean));
    }
    Ok(Value::List((result).into()))
}

/// The most trials, or the largest mean, drawn one event at a time.
const DRAW_EACH_LIMIT: u64 = 1_000_000;

fn builtin_rbinom(args: Vec<Value>) -> Result<Value> {
    let n = crate::arguments::draws(&args[0], "rbinom")?;
    let (trials, p) = binomial_shape(&args, "rbinom")?;
    let mut result = Vec::with_capacity(n);
    for _ in 0..n {
        // One draw placed on the distribution, where a draw for every trial
        // would take too long.
        if trials > DRAW_EACH_LIMIT {
            let cdf = |k: u64| bl_core::bio_core::stats_ops::binom_cdf(k, trials, p);
            let k = crate::stats_extra::smallest_count(xorshift_f64(), Some(trials), cdf);
            result.push(Value::Int(k as i64));
            continue;
        }
        let mut successes = 0i64;
        for _ in 0..trials {
            if xorshift_f64() < p {
                successes += 1;
            }
        }
        result.push(Value::Int(successes));
    }
    Ok(Value::List((result).into()))
}

fn builtin_rpois(args: Vec<Value>) -> Result<Value> {
    let n = crate::arguments::draws(&args[0], "rpois")?;
    let lambda = poisson_mean(&args[1], "rpois")?;
    let mut result = Vec::with_capacity(n);
    for _ in 0..n {
        if lambda == 0.0 {
            result.push(Value::Int(0));
            continue;
        }
        if lambda > DRAW_EACH_LIMIT as f64 {
            let cdf = |k: u64| bl_core::bio_core::stats_ops::poisson_cdf_exact(k, lambda);
            let k = crate::stats_extra::smallest_count(xorshift_f64(), None, cdf);
            result.push(Value::Int(k as i64));
            continue;
        }
        // Log-space Knuth algorithm: equivalent to the product-of-uniforms approach but
        // uses log-sum to avoid exp(-lambda) underflowing to 0 for large lambda values.
        // Break condition: sum(ln(U_i)) <= -lambda, same as product(U_i) <= exp(-lambda).
        let mut k = 0i64;
        let mut log_p = 0.0f64;
        loop {
            log_p += xorshift_f64().ln();
            if log_p <= -lambda {
                break;
            }
            k += 1;
        }
        result.push(Value::Int(k));
    }
    Ok(Value::List((result).into()))
}

/// Where a run of random numbers is: the xorshift64 state, the seed it began
/// with, and how many runs of their own it has given to other work.
#[derive(Clone, Copy)]
pub(crate) struct Random {
    state: u64,
    seed: u64,
    given: u64,
}

// The run in force on this thread, set by set_seed().
thread_local! {
    static RANDOM: std::cell::Cell<Random> = const {
        std::cell::Cell::new(Random { state: 0x12345678_9abcdef0, seed: 0, given: 0 })
    };
}

const GOLDEN: u64 = 0x9E3779B97F4A7C15;

/// splitmix64: neighbouring numbers give results that have nothing in common.
fn mixed(n: u64) -> u64 {
    let mut s = n.wrapping_add(GOLDEN);
    s = (s ^ (s >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    s = (s ^ (s >> 27)).wrapping_mul(0x94D049BB133111EB);
    s ^ (s >> 31)
}

impl Random {
    fn new(seed: u64) -> Self {
        Random {
            state: mixed(seed).max(1), // xorshift must not be zero
            seed,
            given: 0,
        }
    }

    /// A run for work that goes on beside this thread's. It follows from the
    /// seed and from how many were given before, and leaves the numbers this
    /// thread will draw as they are.
    pub(crate) fn for_other_work() -> Self {
        RANDOM.with(|random| {
            let mut here = random.get();
            let seed =
                mixed(here.seed ^ 0x5851F42D4C957F2D).wrapping_add(here.given.wrapping_mul(GOLDEN));
            here.given += 1;
            random.set(here);
            Random::new(mixed(seed))
        })
    }

    /// The run for item `n` of some work, whichever thread does it.
    pub(crate) fn for_item(self, n: usize) -> Self {
        Random::new(mixed(self.seed).wrapping_add((n as u64).wrapping_mul(GOLDEN)))
    }

    pub(crate) fn install(self) {
        RANDOM.with(|random| random.set(self));
    }

    /// Does `work` with this run in force, and keeps how far it came.
    pub(crate) fn during<T>(&mut self, work: impl FnOnce() -> T) -> T {
        let before = RANDOM.with(|random| random.replace(*self));
        let result = work();
        *self = RANDOM.with(|random| random.replace(before));
        result
    }
}

/// Thread-local xorshift64 PRNG (same as used in random() builtin).
fn xorshift_f64() -> f64 {
    let x = xorshift_next_u64();
    (x >> 11) as f64 / (1u64 << 53) as f64
}

pub(crate) fn xorshift_next_u64() -> u64 {
    RANDOM.with(|random| {
        let mut here = random.get();
        let mut x = here.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        here.state = x;
        random.set(here);
        x
    })
}

/// set_seed(n) — set the PRNG state for reproducible random sequences.
fn builtin_set_seed(args: Vec<Value>) -> Result<Value> {
    let seed = require_int(&args[0], "set_seed")? as u64;
    set_random_seed(seed);
    Ok(Value::Nil)
}

/// Seed the runtime PRNG from a host integration such as `bl run --seed`.
/// This uses exactly the same stream as the public `set_seed()` builtin.
pub fn set_random_seed(seed: u64) {
    Random::new(seed).install();
}

/// power_t_test(effect_size, alpha?, power?, options?) — required sample size per group.
/// Returns {n, n_raw, effect_size, alpha, power, method}. The default uses an
/// independently implemented noncentral-t solver. Pass `{n: 20}` as the fourth
/// argument to calculate achieved power, or `{method: "normal"}` to request the
/// earlier large-sample approximation.
fn builtin_power_t_test(args: Vec<Value>) -> Result<Value> {
    let d = require_num(&args[0], "power_t_test")?;
    let alpha = crate::arguments::number_or(args.get(1), 0.05, "power_t_test", "alpha")?;
    let power = crate::arguments::number_or(args.get(2), 0.80, "power_t_test", "power")?;

    if d <= 0.0 {
        return Err(BioLangError::type_error(
            "power_t_test() effect_size must be positive",
            None,
        ));
    }
    if alpha <= 0.0 || alpha >= 1.0 {
        return Err(BioLangError::type_error(
            "power_t_test() alpha must be in (0, 1)",
            None,
        ));
    }
    if power <= 0.0 || power >= 1.0 {
        return Err(BioLangError::type_error(
            "power_t_test() power must be in (0, 1)",
            None,
        ));
    }

    let (method, requested_n, strict) = match args.get(3) {
        None => ("noncentral_t", None, true),
        Some(Value::Record(options)) => {
            let method = match options.get("method") {
                None => "noncentral_t",
                Some(Value::Str(method)) => method.as_str(),
                Some(other) => {
                    return Err(BioLangError::type_error(
                        format!("power_t_test() method must be Str, got {}", other.type_of()),
                        None,
                    ));
                }
            };
            let requested_n = match options.get("n") {
                None => None,
                Some(value) => Some(to_f64(value).ok_or_else(|| {
                    BioLangError::type_error("power_t_test() n must be numeric", None)
                })?),
            };
            let strict = match options.get("strict") {
                None => true,
                Some(Value::Bool(value)) => *value,
                Some(other) => {
                    return Err(BioLangError::type_error(
                        format!(
                            "power_t_test() strict must be Bool, got {}",
                            other.type_of()
                        ),
                        None,
                    ));
                }
            };
            (method, requested_n, strict)
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "power_t_test() options must be Record, got {}",
                    other.type_of()
                ),
                None,
            ));
        }
    };

    if let Some(n_raw) = requested_n {
        if n_raw <= 1.0 {
            return Err(BioLangError::type_error(
                "power_t_test() n must be greater than 1",
                None,
            ));
        }
        let achieved_power = match method {
            "noncentral_t" | "noncentral-t" | "exact" => {
                bl_core::bio_core::stats_ops::two_sample_t_power_strict(n_raw, d, alpha, strict)
            }
            "normal" | "approximate" => {
                let z_alpha = bl_core::bio_core::stats_ops::normal_quantile(1.0 - alpha / 2.0);
                bl_core::bio_core::stats_ops::normal_cdf(d * (n_raw / 2.0).sqrt() - z_alpha)
            }
            other => {
                return Err(BioLangError::type_error(
                    format!("power_t_test() method must be noncentral_t or normal, got '{other}'"),
                    None,
                ));
            }
        };
        return Ok(make_record(vec![
            ("n", Value::Float(n_raw)),
            ("n_raw", Value::Float(n_raw)),
            ("effect_size", Value::Float(d)),
            ("alpha", Value::Float(alpha)),
            ("power", Value::Float(achieved_power)),
            ("method", Value::Str(method.into())),
            ("strict", Value::Bool(strict)),
        ]));
    }

    let n_raw = match method {
        "noncentral_t" | "noncentral-t" | "exact" => {
            bl_core::bio_core::stats_ops::two_sample_t_required_n_strict(d, alpha, power, strict)
        }
        "normal" | "approximate" => {
            let z_alpha = bl_core::bio_core::stats_ops::normal_quantile(1.0 - alpha / 2.0);
            let z_beta = bl_core::bio_core::stats_ops::normal_quantile(power);
            2.0 * ((z_alpha + z_beta) / d).powi(2)
        }
        other => {
            return Err(BioLangError::type_error(
                format!("power_t_test() method must be noncentral_t or normal, got '{other}'"),
                None,
            ));
        }
    };
    let n = n_raw.ceil() as i64;

    let mut m = RecordMap::new();
    m.insert("n".to_string(), Value::Int(n));
    m.insert("effect_size".to_string(), Value::Float(d));
    m.insert("alpha".to_string(), Value::Float(alpha));
    m.insert("power".to_string(), Value::Float(power));
    m.insert("n_raw".to_string(), Value::Float(n_raw));
    m.insert("method".to_string(), Value::Str(method.into()));
    m.insert("strict".to_string(), Value::Bool(strict));
    Ok(Value::Record((m).into()))
}

/// power_prop_test(p1, p2, {n: ...}) computes achieved power for an equal-size
/// two-group comparison of proportions. Replace `n` with `power` to solve for
/// the required sample size per group. This is the unpooled normal
/// approximation used by R's stats::power.prop.test for a two-sided test.
fn builtin_power_prop_test(args: Vec<Value>) -> Result<Value> {
    let p1 = require_num(&args[0], "power_prop_test")?;
    let p2 = require_num(&args[1], "power_prop_test")?;
    if !(0.0..=1.0).contains(&p1) || !(0.0..=1.0).contains(&p2) || p1 == p2 {
        return Err(BioLangError::type_error(
            "power_prop_test() p1 and p2 must be distinct probabilities in [0, 1]",
            None,
        ));
    }
    let Value::Record(options) = &args[2] else {
        return Err(BioLangError::type_error(
            format!(
                "power_prop_test() options must be Record, got {}",
                args[2].type_of()
            ),
            None,
        ));
    };
    for name in options.keys() {
        if !matches!(name.as_str(), "n" | "power" | "alpha") {
            return Err(BioLangError::type_error(
                format!("power_prop_test() unknown option '{name}'"),
                None,
            ));
        }
    }
    let alpha = options
        .get("alpha")
        .and_then(Value::as_float)
        .unwrap_or(0.05);
    if !(0.0..1.0).contains(&alpha) {
        return Err(BioLangError::type_error(
            "power_prop_test() alpha must be in (0, 1)",
            None,
        ));
    }
    let n = options.get("n").and_then(Value::as_float);
    let target_power = options.get("power").and_then(Value::as_float);
    if n.is_some() == target_power.is_some() {
        return Err(BioLangError::type_error(
            "power_prop_test() provide exactly one of options 'n' or 'power'",
            None,
        ));
    }

    let pooled = (p1 + p2) / 2.0;
    let null_sd = (2.0 * pooled * (1.0 - pooled)).sqrt();
    let alternative_sd = (p1 * (1.0 - p1) + p2 * (1.0 - p2)).sqrt();
    let difference = (p1 - p2).abs();
    let z_alpha = bl_core::bio_core::stats_ops::normal_quantile(1.0 - alpha / 2.0);

    let (n_raw, power) = if let Some(n) = n {
        if n <= 0.0 {
            return Err(BioLangError::type_error(
                "power_prop_test() n must be positive",
                None,
            ));
        }
        let z = (n.sqrt() * difference - z_alpha * null_sd) / alternative_sd;
        (n, bl_core::bio_core::stats_ops::normal_cdf(z))
    } else {
        let power = target_power.expect("exactly one of n or power was checked");
        if !(0.0..1.0).contains(&power) {
            return Err(BioLangError::type_error(
                "power_prop_test() power must be in (0, 1)",
                None,
            ));
        }
        let z_power = bl_core::bio_core::stats_ops::normal_quantile(power);
        let n_raw = ((z_alpha * null_sd + z_power * alternative_sd) / difference).powi(2);
        (n_raw, power)
    };

    Ok(make_record(vec![
        ("p1", Value::Float(p1)),
        ("p2", Value::Float(p2)),
        ("alpha", Value::Float(alpha)),
        ("power", Value::Float(power)),
        ("n_raw", Value::Float(n_raw)),
        ("n", Value::Int(n_raw.ceil() as i64)),
        ("method", Value::Str("two_sample_proportions_normal".into())),
        ("note", Value::Str("n is per group".into())),
    ]))
}

/// The options record of a power function, checked against the names it
/// accepts, with alpha read and validated.
fn power_options<'a>(
    value: &'a Value,
    func: &str,
    allowed: &[&str],
) -> Result<(&'a RecordMap, f64)> {
    let Value::Record(options) = value else {
        return Err(BioLangError::type_error(
            format!("{func}() options must be Record, got {}", value.type_of()),
            None,
        ));
    };
    for name in options.keys() {
        if !allowed.contains(&name.as_str()) {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() unknown option '{name}' (expected one of: {})",
                    allowed.join(", ")
                ),
                None,
            ));
        }
    }
    let alpha = power_option_number(options, "alpha", func)?.unwrap_or(0.05);
    if !(alpha > 0.0 && alpha < 1.0) {
        return Err(BioLangError::type_error(
            format!("{func}() alpha must be in (0, 1)"),
            None,
        ));
    }
    Ok((options, alpha))
}

fn power_option_number(options: &RecordMap, name: &str, func: &str) -> Result<Option<f64>> {
    match options.get(name) {
        None => Ok(None),
        Some(value) => value.as_float().map(Some).ok_or_else(|| {
            BioLangError::type_error(
                format!("{func}() {name} must be a number, got {}", value.type_of()),
                None,
            )
        }),
    }
}

fn power_target(options: &RecordMap, func: &str) -> Result<Option<f64>> {
    let power = power_option_number(options, "power", func)?;
    if let Some(power) = power {
        if !(power > 0.0 && power < 1.0) {
            return Err(BioLangError::type_error(
                format!("{func}() power must be in (0, 1)"),
                None,
            ));
        }
    }
    Ok(power)
}

/// The smallest x in [lower, ...) where an increasing `f(x)` reaches `target`,
/// by doubling an upper bound and then bisecting.
fn solve_increasing(mut f: impl FnMut(f64) -> f64, target: f64, lower: f64) -> f64 {
    let mut lo = lower;
    let mut hi = lower.max(1.0) * 2.0;
    while f(hi) < target {
        lo = hi;
        hi *= 2.0;
        if hi > 1e12 {
            return f64::INFINITY;
        }
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if mid <= lo || mid >= hi {
            break;
        }
        if f(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// power_anova(k, f, {n | power, alpha}) — one-way ANOVA with k equal groups
/// and Cohen's f, as pwr::pwr.anova.test: the power for n per group, or the n
/// per group that reaches the power. Uses the noncentral F with
/// noncentrality k * n * f^2.
fn builtin_power_anova(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::stats_ops::{f_distribution_quantile, noncentral_f_cdf};
    let func = "power_anova";
    let k = require_num(&args[0], func)?;
    let f = require_num(&args[1], func)?;
    if k < 2.0 || k.fract() != 0.0 {
        return Err(BioLangError::type_error(
            "power_anova() k must be a whole number of groups, at least 2",
            None,
        ));
    }
    if !(f > 0.0) {
        return Err(BioLangError::type_error(
            "power_anova() effect size f must be positive",
            None,
        ));
    }
    let (options, alpha) = power_options(&args[2], func, &["n", "power", "alpha"])?;
    let n = power_option_number(options, "n", func)?;
    let target = power_target(options, func)?;
    if n.is_some() == target.is_some() {
        return Err(BioLangError::type_error(
            "power_anova() provide exactly one of options 'n' or 'power'",
            None,
        ));
    }
    let power_at = |n: f64| {
        let df1 = k - 1.0;
        let df2 = k * (n - 1.0);
        let critical = f_distribution_quantile(1.0 - alpha, df1, df2);
        1.0 - noncentral_f_cdf(critical, df1, df2, k * n * f * f)
    };
    let (n_raw, power) = match n {
        Some(n) => {
            if n < 2.0 {
                return Err(BioLangError::type_error(
                    "power_anova() n must be at least 2 per group",
                    None,
                ));
            }
            (n, power_at(n))
        }
        None => {
            let target = target.expect("exactly one of n or power was checked");
            (solve_increasing(power_at, target, 2.0), target)
        }
    };
    Ok(make_record(vec![
        ("k", Value::Int(k as i64)),
        ("effect_size", Value::Float(f)),
        ("alpha", Value::Float(alpha)),
        ("power", Value::Float(power)),
        ("n_raw", Value::Float(n_raw)),
        ("n", Value::Int(n_raw.ceil() as i64)),
        ("method", Value::Str("one_way_anova_noncentral_f".into())),
        ("note", Value::Str("n is per group".into())),
    ]))
}

/// power_survival(hr, {power | events | n_treatment + n_control, ...}) —
/// planning a two-arm survival comparison by the log-rank test.
///
/// method "schoenfeld" (default) needs (z_a/2 + z_b)^2 (1+k)^2 / (k log(HR)^2)
/// events; "freedman" needs ((k HR + 1)/(HR - 1))^2 (z_a/2 + z_b)^2 / k, as
/// powerSurvEpi::ssizeCT.default. k is the allocation ratio treatment:control.
/// With p_event (one probability, or [treatment, control]) the events become
/// subjects per arm; given subjects per arm, the expected events give the power.
fn builtin_power_survival(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::stats_ops::{normal_cdf, normal_quantile};
    let func = "power_survival";
    let hr = require_num(&args[0], func)?;
    if !(hr > 0.0) || hr == 1.0 {
        return Err(BioLangError::type_error(
            "power_survival() hazard ratio must be positive and not 1",
            None,
        ));
    }
    let (options, alpha) = power_options(
        &args[1],
        func,
        &[
            "power",
            "events",
            "n_treatment",
            "n_control",
            "p_event",
            "ratio",
            "alpha",
            "method",
        ],
    )?;
    let method = match options.get("method") {
        None => "schoenfeld",
        Some(Value::Str(m)) if m == "schoenfeld" || m == "freedman" => m.as_str(),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "power_survival() method must be \"schoenfeld\" or \"freedman\", got {other}"
                ),
                None,
            ))
        }
    };
    let p_event = match options.get("p_event") {
        None => None,
        Some(Value::List(pair)) if pair.len() == 2 => {
            match (pair[0].as_float(), pair[1].as_float()) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            }
            .map(Some)
            .ok_or_else(|| {
                BioLangError::type_error("power_survival() p_event must hold two numbers", None)
            })?
        }
        Some(value) => match value.as_float() {
            Some(p) => Some((p, p)),
            None => {
                return Err(BioLangError::type_error(
                    "power_survival() p_event must be a probability or [treatment, control]",
                    None,
                ))
            }
        },
    };
    if let Some((a, b)) = p_event {
        if !(a > 0.0 && a <= 1.0 && b > 0.0 && b <= 1.0) {
            return Err(BioLangError::type_error(
                "power_survival() event probabilities must be in (0, 1]",
                None,
            ));
        }
    }
    let target = power_target(options, func)?;
    let events = power_option_number(options, "events", func)?;
    let n_treatment = power_option_number(options, "n_treatment", func)?;
    let n_control = power_option_number(options, "n_control", func)?;
    let ratio = power_option_number(options, "ratio", func)?;
    let given = [
        target.is_some(),
        events.is_some(),
        n_treatment.is_some() || n_control.is_some(),
    ];
    if given.iter().filter(|g| **g).count() != 1 {
        return Err(BioLangError::type_error(
            "power_survival() provide exactly one of 'power', 'events', or 'n_treatment' with 'n_control'",
            None,
        ));
    }

    let z_alpha = normal_quantile(1.0 - alpha / 2.0);
    let power_from_events = |k: f64, m: f64| match method {
        "freedman" => normal_cdf((k * m).sqrt() * (hr - 1.0).abs() / (k * hr + 1.0) - z_alpha),
        _ => normal_cdf((m * k).sqrt() / (1.0 + k) * hr.ln().abs() - z_alpha),
    };

    let mut fields: Vec<(&str, Value)> = vec![
        ("hr", Value::Float(hr)),
        ("method", Value::Str(method.into())),
        ("alpha", Value::Float(alpha)),
    ];
    if n_treatment.is_some() || n_control.is_some() {
        let (Some(nt), Some(nc)) = (n_treatment, n_control) else {
            return Err(BioLangError::type_error(
                "power_survival() give both 'n_treatment' and 'n_control'",
                None,
            ));
        };
        let Some((pt, pc)) = p_event else {
            return Err(BioLangError::type_error(
                "power_survival() subjects per arm need 'p_event' to turn them into events",
                None,
            ));
        };
        if ratio.is_some() {
            return Err(BioLangError::type_error(
                "power_survival() the ratio follows from n_treatment / n_control; leave 'ratio' out",
                None,
            ));
        }
        if !(nt > 0.0 && nc > 0.0) {
            return Err(BioLangError::type_error(
                "power_survival() subjects per arm must be positive",
                None,
            ));
        }
        let k = nt / nc;
        let m = nt * pt + nc * pc;
        fields.extend([
            ("ratio", Value::Float(k)),
            ("power", Value::Float(power_from_events(k, m))),
            ("events_raw", Value::Float(m)),
            ("events", Value::Int(m.ceil() as i64)),
            ("n_treatment", Value::Float(nt)),
            ("n_control", Value::Float(nc)),
        ]);
        return Ok(make_record(fields));
    }

    let k = ratio.unwrap_or(1.0);
    if !(k > 0.0) {
        return Err(BioLangError::type_error(
            "power_survival() ratio must be positive",
            None,
        ));
    }
    fields.push(("ratio", Value::Float(k)));
    if let Some(m) = events {
        if !(m > 0.0) {
            return Err(BioLangError::type_error(
                "power_survival() events must be positive",
                None,
            ));
        }
        fields.extend([
            ("power", Value::Float(power_from_events(k, m))),
            ("events_raw", Value::Float(m)),
            ("events", Value::Int(m.ceil() as i64)),
        ]);
        return Ok(make_record(fields));
    }

    let power = target.expect("exactly one target was checked");
    let z = z_alpha + normal_quantile(power);
    let m = match method {
        "freedman" => ((k * hr + 1.0) / (hr - 1.0)).powi(2) * z * z / k,
        _ => z * z * (1.0 + k).powi(2) / (k * hr.ln().powi(2)),
    };
    fields.extend([
        ("power", Value::Float(power)),
        ("events_raw", Value::Float(m)),
        ("events", Value::Int(m.ceil() as i64)),
    ]);
    if let Some((pt, pc)) = p_event {
        let denominator = k * pt + pc;
        let nt = (m * k / denominator).ceil();
        let nc = (m / denominator).ceil();
        fields.extend([
            ("n_treatment", Value::Int(nt as i64)),
            ("n_control", Value::Int(nc as i64)),
            ("n", Value::Int((nt + nc) as i64)),
        ]);
    }
    Ok(make_record(fields))
}

/// power_cluster(delta, sd, m, icc, {power | clusters, alpha, ratio}) — a
/// cluster randomised trial comparing means, as CRTSize::n4means: clusters
/// per arm of size m, inflated by the design effect 1 + (m - 1) * icc, with
/// its t correction when fewer than 30 clusters are needed.
fn builtin_power_cluster(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::stats_ops::{
        normal_cdf, normal_quantile, students_t_cdf, students_t_quantile,
    };
    let func = "power_cluster";
    let delta = require_num(&args[0], func)?.abs();
    let sd = require_num(&args[1], func)?;
    let m = require_num(&args[2], func)?;
    let icc = require_num(&args[3], func)?;
    if !(delta > 0.0) || !(sd > 0.0) {
        return Err(BioLangError::type_error(
            "power_cluster() delta must be non-zero and sd positive",
            None,
        ));
    }
    if !(m > 1.0) {
        return Err(BioLangError::type_error(
            "power_cluster() cluster size m must be greater than 1",
            None,
        ));
    }
    if !(0.0..1.0).contains(&icc) {
        return Err(BioLangError::type_error(
            "power_cluster() icc must be in [0, 1)",
            None,
        ));
    }
    let (options, alpha) = power_options(&args[4], func, &["power", "clusters", "alpha", "ratio"])?;
    let target = power_target(options, func)?;
    let clusters = power_option_number(options, "clusters", func)?;
    if target.is_some() == clusters.is_some() {
        return Err(BioLangError::type_error(
            "power_cluster() provide exactly one of options 'power' or 'clusters'",
            None,
        ));
    }
    let ratio = power_option_number(options, "ratio", func)?.unwrap_or(1.0);
    if !(ratio > 0.0) {
        return Err(BioLangError::type_error(
            "power_cluster() ratio must be positive",
            None,
        ));
    }
    // n4means rounds the cluster size up before using it.
    let m = m.ceil();
    let design_effect = 1.0 + (m - 1.0) * icc;
    let scale = 2.0 * sd * sd * design_effect / (m * delta * delta);

    let (n, power) = match clusters {
        Some(n) => {
            if !(n > 1.0) {
                return Err(BioLangError::type_error(
                    "power_cluster() clusters must be more than 1 per arm",
                    None,
                ));
            }
            let signal = (n / scale).sqrt();
            let power = if n < 30.0 {
                let df = 2.0 * (n - 1.0);
                students_t_cdf(signal - students_t_quantile(1.0 - alpha / 2.0, df), df)
            } else {
                normal_cdf(signal - normal_quantile(1.0 - alpha / 2.0))
            };
            (n, power)
        }
        None => {
            let power = target.expect("exactly one of power or clusters was checked");
            let z = normal_quantile(1.0 - alpha / 2.0) + normal_quantile(power);
            let mut n = scale * z * z;
            if n < 30.0 {
                // The same fixed-point refinement, and the same stopping rule
                // (a change of at most one cluster), as n4means.
                let mut previous = 0.0;
                while (n - previous).abs() > 1.0 {
                    previous = n;
                    let df = (2.0 * (previous - 1.0)).max(1.0);
                    let t =
                        students_t_quantile(1.0 - alpha / 2.0, df) + students_t_quantile(power, df);
                    n = scale * t * t;
                }
            }
            (n, power)
        }
    };
    let treatment = 0.5 * n * (1.0 + 1.0 / ratio);
    let control = 0.5 * n * (1.0 + ratio);
    Ok(make_record(vec![
        ("delta", Value::Float(delta)),
        ("sd", Value::Float(sd)),
        ("m", Value::Int(m as i64)),
        ("icc", Value::Float(icc)),
        ("design_effect", Value::Float(design_effect)),
        ("alpha", Value::Float(alpha)),
        ("power", Value::Float(power)),
        ("clusters_raw", Value::Float(n)),
        ("clusters", Value::Int(n.ceil() as i64)),
        ("clusters_treatment", Value::Int(treatment.ceil() as i64)),
        ("clusters_control", Value::Int(control.ceil() as i64)),
        ("method", Value::Str("cluster_means_n4means".into())),
    ]))
}

// ── Population Genetics & RNA-seq Normalization ─────────────────────────────

/// tpm(counts, lengths) — Transcripts Per Million normalization.
/// RPK = count / (length / 1000); TPM = RPK / sum(RPK) * 1e6.
/// Both lists must be the same length. Returns List<Float>.
fn builtin_tpm(args: Vec<Value>) -> Result<Value> {
    // A table of gene and count with a table of gene and length is the bio
    // library's form. This name answers first, so it has to pass that on: the
    // form was documented, but asked for lists and failed.
    if matches!((&args[0], &args[1]), (Value::Table(_), Value::Table(_))) {
        // The bio library is not in the browser build.
        #[cfg(feature = "files")]
        return bl_bio::call_bio_builtin("tpm", args);
        #[cfg(not(feature = "files"))]
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "tpm(): two tables of gene, count and gene, length need the CLI; \
             in the browser, pass a list of counts and a list of lengths",
            None,
        ));
    }
    let counts = require_num_list(&args[0], "tpm")?;
    let lengths = require_num_list(&args[1], "tpm")?;
    if counts.len() != lengths.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "tpm() counts length ({}) must match lengths length ({})",
                counts.len(),
                lengths.len()
            ),
            None,
        ));
    }
    // Compute RPK for each gene
    let rpk: Vec<f64> = counts
        .iter()
        .zip(lengths.iter())
        .map(|(&c, &l)| {
            let l_kb = l / 1000.0;
            if l_kb == 0.0 {
                0.0
            } else {
                c / l_kb
            }
        })
        .collect();
    let rpk_sum: f64 = rpk.iter().sum();
    if rpk_sum == 0.0 {
        return Ok(Value::List((vec![Value::Float(0.0); counts.len()]).into()));
    }
    let scale = 1_000_000.0 / rpk_sum;
    Ok(Value::List(
        rpk.into_iter()
            .map(|r| Value::Float(r * scale))
            .collect::<Vec<_>>()
            .into(),
    ))
}

/// rpkm(counts, lengths, total_mapped?) — Reads Per Kilobase per Million mapped reads.
/// total_mapped defaults to sum(counts) if not provided.
/// Returns List<Float>.
fn builtin_rpkm(args: Vec<Value>) -> Result<Value> {
    let counts = require_num_list(&args[0], "rpkm")?;
    let lengths = require_num_list(&args[1], "rpkm")?;
    if counts.len() != lengths.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "rpkm() counts length ({}) must match lengths length ({})",
                counts.len(),
                lengths.len()
            ),
            None,
        ));
    }
    let total_mapped = if args.len() >= 3 {
        require_num(&args[2], "rpkm")?
    } else {
        counts.iter().sum::<f64>()
    };
    let total_mapped_millions = total_mapped / 1_000_000.0;
    if total_mapped_millions == 0.0 {
        return Ok(Value::List((vec![Value::Float(0.0); counts.len()]).into()));
    }
    let result: Vec<Value> = counts
        .iter()
        .zip(lengths.iter())
        .map(|(&c, &l)| {
            let l_kb = l / 1000.0;
            let rpkm_val = if l_kb == 0.0 {
                0.0
            } else {
                c / (l_kb * total_mapped_millions)
            };
            Value::Float(rpkm_val)
        })
        .collect();
    Ok(Value::List((result).into()))
}

/// hardy_weinberg(aa_count, ab_count, bb_count) — Chi-square test for HWE.
/// Returns Record{p, q, n, obs_aa, obs_ab, obs_bb, exp_aa, exp_ab, exp_bb,
///                chi2, p_value, in_equilibrium}.
fn builtin_hardy_weinberg(args: Vec<Value>) -> Result<Value> {
    let obs_aa = require_num(&args[0], "hardy_weinberg")?;
    let obs_ab = require_num(&args[1], "hardy_weinberg")?;
    let obs_bb = require_num(&args[2], "hardy_weinberg")?;
    let n = obs_aa + obs_ab + obs_bb;
    if n == 0.0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "hardy_weinberg() total count must be > 0",
            None,
        ));
    }
    // Allele frequencies
    let p = (2.0 * obs_aa + obs_ab) / (2.0 * n);
    let q = 1.0 - p;
    // Expected counts under HWE
    let exp_aa = p * p * n;
    let exp_ab = 2.0 * p * q * n;
    let exp_bb = q * q * n;
    // Chi-square statistic (1 df for biallelic locus)
    let chi2_val = if exp_aa > 0.0 {
        (obs_aa - exp_aa).powi(2) / exp_aa
    } else {
        0.0
    } + if exp_ab > 0.0 {
        (obs_ab - exp_ab).powi(2) / exp_ab
    } else {
        0.0
    } + if exp_bb > 0.0 {
        (obs_bb - exp_bb).powi(2) / exp_bb
    } else {
        0.0
    };
    let p_value = bl_core::bio_core::stats_ops::chi_square_sf(chi2_val, 1);
    let in_equilibrium = p_value > 0.05;
    Ok(make_record(vec![
        ("p", Value::Float(p)),
        ("q", Value::Float(q)),
        ("n", Value::Float(n)),
        ("obs_aa", Value::Float(obs_aa)),
        ("obs_ab", Value::Float(obs_ab)),
        ("obs_bb", Value::Float(obs_bb)),
        ("exp_aa", Value::Float(exp_aa)),
        ("exp_ab", Value::Float(exp_ab)),
        ("exp_bb", Value::Float(exp_bb)),
        ("chi2", Value::Float(chi2_val)),
        ("p_value", Value::Float(p_value)),
        ("in_equilibrium", Value::Bool(in_equilibrium)),
    ]))
}

/// fst(pop_a_freqs, pop_b_freqs) — Wright's FST per locus.
/// Both inputs are List<Float> of allele frequencies at each locus.
/// Returns Record{fst_mean: Float, fst_per_locus: List<Float>, n_loci: Int}.
fn builtin_fst(args: Vec<Value>) -> Result<Value> {
    let freqs_a = require_num_list(&args[0], "fst")?;
    let freqs_b = require_num_list(&args[1], "fst")?;
    if freqs_a.len() != freqs_b.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "fst() pop_a_freqs length ({}) must match pop_b_freqs length ({})",
                freqs_a.len(),
                freqs_b.len()
            ),
            None,
        ));
    }
    let n_loci = freqs_a.len();
    let mut fst_per_locus: Vec<f64> = Vec::with_capacity(n_loci);
    for (&p1, &p2) in freqs_a.iter().zip(freqs_b.iter()) {
        let pt = (p1 + p2) / 2.0;
        let ht = 2.0 * pt * (1.0 - pt);
        let hs = (2.0 * p1 * (1.0 - p1) + 2.0 * p2 * (1.0 - p2)) / 2.0;
        let fst_locus = if ht == 0.0 {
            0.0
        } else {
            ((ht - hs) / ht).max(0.0)
        };
        fst_per_locus.push(fst_locus);
    }
    let fst_mean = if n_loci == 0 {
        0.0
    } else {
        fst_per_locus.iter().sum::<f64>() / n_loci as f64
    };
    Ok(make_record(vec![
        ("fst_mean", Value::Float(fst_mean)),
        (
            "fst_per_locus",
            Value::List(
                fst_per_locus
                    .into_iter()
                    .map(Value::Float)
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
        ("n_loci", Value::Int(n_loci as i64)),
    ]))
}

// ── Advanced Statistical Methods ────────────────────────────────────────────

fn builtin_mutual_information(args: Vec<Value>) -> Result<Value> {
    let x = require_num_list(&args[0], "mutual_information")?;
    let y = require_num_list(&args[1], "mutual_information")?;
    if x.len() != y.len() || x.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "mutual_information() requires equal-length non-empty lists",
            None,
        ));
    }
    let n_bins = 10usize;
    let x_min = x.iter().cloned().fold(f64::INFINITY, f64::min);
    let x_max = x.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let y_min = y.iter().cloned().fold(f64::INFINITY, f64::min);
    let y_max = y.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let x_range = (x_max - x_min).max(1e-10);
    let y_range = (y_max - y_min).max(1e-10);
    let n = x.len() as f64;
    let mut joint = vec![vec![0usize; n_bins]; n_bins];
    for (xi, yi) in x.iter().zip(y.iter()) {
        let bx = (((xi - x_min) / x_range) * n_bins as f64).floor() as usize;
        let by = (((yi - y_min) / y_range) * n_bins as f64).floor() as usize;
        let bx = bx.min(n_bins - 1);
        let by = by.min(n_bins - 1);
        joint[bx][by] += 1;
    }
    let mut hx = 0.0f64;
    let mut hy = 0.0f64;
    let mut hxy = 0.0f64;
    let mut px = vec![0.0f64; n_bins];
    let mut py = vec![0.0f64; n_bins];
    for i in 0..n_bins {
        for j in 0..n_bins {
            px[i] += joint[i][j] as f64;
            py[j] += joint[i][j] as f64;
        }
    }
    for i in 0..n_bins {
        px[i] /= n;
        py[i] /= n;
    }
    for &p in &px {
        if p > 0.0 {
            hx -= p * p.log2();
        }
    }
    for &p in &py {
        if p > 0.0 {
            hy -= p * p.log2();
        }
    }
    for i in 0..n_bins {
        for j in 0..n_bins {
            let p = joint[i][j] as f64 / n;
            if p > 0.0 {
                hxy -= p * p.log2();
            }
        }
    }
    Ok(Value::Float((hx + hy - hxy).max(0.0)))
}

fn builtin_pca(args: Vec<Value>) -> Result<Value> {
    // Extract matrix: rows=samples, cols=features
    let matrix: Vec<Vec<f64>> = match &args[0] {
        Value::Table(t) => t
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|v| matrix_cell(v, "pca"))
                    .collect::<Result<Vec<f64>>>()
            })
            .collect::<Result<Vec<_>>>()?,
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::List(inner) => inner
                    .iter()
                    .map(|x| matrix_cell(x, "pca"))
                    .collect::<Result<Vec<f64>>>(),
                _ => Ok(vec![matrix_cell(v, "pca")?]),
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "pca() requires Table or List of Lists, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let (count, sign) = pca_count_and_sign(&args)?;
    let n_components = crate::arguments::whole_or(count, 50, "pca", "n_components")?
        .min(matrix.len())
        .min(matrix.first().map_or(0, Vec::len));
    let mut pca = bl_core::bio_core::stats_ops::principal_component_analysis(&matrix, n_components)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, format!("pca(): {e}"), None))?;
    bl_core::bio_core::stats_ops::orient_components(&mut pca, sign);
    Ok(Value::Record(pca_fields(&pca).into()))
}

/// pca(data, n?, {sign}?): the number of components, if given, and the rule
/// for each one's sign, from the options that may follow the data or the number.
pub(crate) fn pca_count_and_sign(
    args: &[Value],
) -> Result<(Option<&Value>, bl_core::bio_core::stats_ops::PcaSign)> {
    use bl_core::bio_core::stats_ops::PcaSign;
    let (count, options) = match (args.get(1), args.get(2)) {
        (Some(Value::Record(options)), None) => (None, Some(options)),
        (count, Some(Value::Record(options))) => (count, Some(options)),
        (_, Some(other)) => {
            return Err(BioLangError::type_error(
                format!(
                    "pca(): options must be a Record such as {{sign: \"loading\"}}, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
        (count, None) => (count, None),
    };
    let Some(options) = options else {
        return Ok((count, PcaSign::Sum));
    };
    crate::options::warn_unknown("pca", options, &["sign"]);
    let sign = match options.get("sign") {
        None => PcaSign::Sum,
        Some(Value::Str(name)) => PcaSign::from_name(name).ok_or_else(|| {
            BioLangError::type_error(
                format!("pca(): sign must be \"sum\", \"loading\" or \"score\", got \"{name}\""),
                None,
            )
        })?,
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("pca(): sign must be a Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    Ok((count, sign))
}

/// What pca() gives for every kind of input: the scores have a row for each
/// sample, the loadings a row for each feature.
pub(crate) fn pca_fields(pca: &bl_core::bio_core::stats_ops::PcaResult) -> RecordMap {
    let list = |values: &[f64]| {
        Value::List(
            values
                .iter()
                .copied()
                .map(Value::Float)
                .collect::<Vec<_>>()
                .into(),
        )
    };
    let rows = |rows: Vec<Value>| Value::List(rows.into());
    let loadings = (0..pca.mean.len())
        .map(|j| list(&pca.components.iter().map(|c| c[j]).collect::<Vec<_>>()))
        .collect();
    RecordMap::from([
        (
            "scores".to_string(),
            rows(pca.transformed_data.iter().map(|row| list(row)).collect()),
        ),
        ("loadings".to_string(), rows(loadings)),
        (
            "explained_variance".to_string(),
            list(&pca.explained_variance),
        ),
        (
            "explained_variance_ratio".to_string(),
            list(&pca.explained_variance_ratio),
        ),
        ("mean".to_string(), list(&pca.mean)),
    ])
}

fn log_rank_events(value: &Value) -> Result<Vec<bool>> {
    let Value::List(items) = value else {
        return Err(BioLangError::type_error(
            "log_rank_test() events must be a List",
            None,
        ));
    };
    items
        .iter()
        .map(|item| survival_event(item, "log_rank_test"))
        .collect()
}

fn log_rank_group_label(value: &Value) -> Result<String> {
    match value {
        Value::Str(value) => Ok(value.clone()),
        Value::Int(value) => Ok(value.to_string()),
        Value::Float(value) if value.is_finite() => Ok(value.to_string()),
        Value::Bool(value) => Ok(value.to_string()),
        _ => Err(BioLangError::type_error(
            "log_rank_test() groups must contain Str, finite numbers, or Bool",
            None,
        )),
    }
}

fn log_rank_groups(times: &[f64], events: &[bool], labels: &[String]) -> Result<Value> {
    if times.len() != events.len() || times.len() != labels.len() || times.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "log_rank_test() time, event, and group lists must have the same non-zero length",
            None,
        ));
    }
    if times.iter().any(|time| !time.is_finite() || *time < 0.0) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "log_rank_test() times must be finite and non-negative",
            None,
        ));
    }

    let mut group_names = Vec::<String>::new();
    let mut group_lookup = HashMap::<String, usize>::new();
    let mut group_index = Vec::with_capacity(labels.len());
    for label in labels {
        let next = group_names.len();
        let index = *group_lookup.entry(label.clone()).or_insert_with(|| {
            group_names.push(label.clone());
            next
        });
        group_index.push(index);
    }
    let groups = group_names.len();
    if groups < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "log_rank_test() requires at least two groups",
            None,
        ));
    }

    let mut event_times = times
        .iter()
        .zip(events)
        .filter_map(|(time, event)| event.then_some(*time))
        .collect::<Vec<_>>();
    event_times.sort_by(f64::total_cmp);
    event_times.dedup_by(|left, right| (*left - *right).abs() <= 1e-12);

    let mut observed = vec![0.0; groups];
    let mut expected = vec![0.0; groups];
    let mut covariance = vec![vec![0.0; groups]; groups];
    for event_time in event_times {
        let mut at_risk = vec![0.0; groups];
        let mut deaths = vec![0.0; groups];
        for index in 0..times.len() {
            let group = group_index[index];
            if times[index] + 1e-12 >= event_time {
                at_risk[group] += 1.0;
            }
            if events[index] && (times[index] - event_time).abs() <= 1e-12 {
                deaths[group] += 1.0;
            }
        }
        let total_risk = at_risk.iter().sum::<f64>();
        let total_deaths = deaths.iter().sum::<f64>();
        if total_risk <= 0.0 || total_deaths <= 0.0 {
            continue;
        }
        for group in 0..groups {
            observed[group] += deaths[group];
            expected[group] += total_deaths * at_risk[group] / total_risk;
        }
        if total_risk > 1.0 {
            let finite_population = total_deaths * (total_risk - total_deaths) / (total_risk - 1.0);
            for left in 0..groups {
                let left_share = at_risk[left] / total_risk;
                for right in 0..groups {
                    let right_share = at_risk[right] / total_risk;
                    covariance[left][right] += finite_population
                        * left_share
                        * if left == right {
                            1.0 - right_share
                        } else {
                            -right_share
                        };
                }
            }
        }
    }

    let df = groups - 1;
    let differences = (0..df)
        .map(|index| observed[index] - expected[index])
        .collect::<Vec<_>>();
    let reduced = covariance
        .iter()
        .take(df)
        .map(|row| row.iter().take(df).copied().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let solved = solve_linear_system(&reduced, &differences).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "log_rank_test() covariance matrix is singular; check empty or duplicate groups",
            None,
        )
    })?;
    let chi_squared = differences
        .iter()
        .zip(&solved)
        .map(|(difference, weight)| difference * weight)
        .sum::<f64>()
        .max(0.0);
    let p_value = bl_core::bio_core::stats_ops::chi_square_sf(chi_squared, df);
    let rows = (0..groups)
        .map(|index| {
            vec![
                Value::Str(group_names[index].clone()),
                Value::Int(group_index.iter().filter(|value| **value == index).count() as i64),
                Value::Float(observed[index]),
                Value::Float(expected[index]),
                Value::Float(observed[index] - expected[index]),
            ]
        })
        .collect();

    Ok(make_record(vec![
        ("statistic", Value::Float(chi_squared)),
        ("chi2", Value::Float(chi_squared)),
        ("df", Value::Int(df as i64)),
        ("p_value", Value::Float(p_value)),
        (
            "groups",
            Value::Table(Table::new(
                vec![
                    "group".into(),
                    "n".into(),
                    "observed".into(),
                    "expected".into(),
                    "observed_minus_expected".into(),
                ],
                rows,
            )),
        ),
    ]))
}

fn builtin_log_rank_test(args: Vec<Value>) -> Result<Value> {
    if args.len() == 3 {
        let times = require_known_list(&args[0], "log_rank_test")?;
        let events = log_rank_events(&args[1])?;
        let Value::List(groups) = &args[2] else {
            return Err(BioLangError::type_error(
                "log_rank_test() groups must be a List",
                None,
            ));
        };
        let labels = groups
            .iter()
            .map(log_rank_group_label)
            .collect::<Result<Vec<_>>>()?;
        return log_rank_groups(&times, &events, &labels);
    }

    let first_times = require_known_list(&args[0], "log_rank_test")?;
    let first_events = log_rank_events(&args[1])?;
    let second_times = require_known_list(&args[2], "log_rank_test")?;
    let second_events = log_rank_events(&args[3])?;
    let second_count = second_events.len();
    let mut times = first_times;
    times.extend(second_times);
    let mut events = first_events;
    events.extend(second_events);
    let mut labels = vec!["group_a".to_string(); events.len() - second_count];
    labels.extend(vec!["group_b".to_string(); second_count]);
    log_rank_groups(&times, &events, &labels)
}

fn builtin_quantile_norm(args: Vec<Value>) -> Result<Value> {
    // Rows are genes (features) and columns samples, the layout of a count
    // matrix: every column is given the same distribution, the mean across
    // samples of the values at each rank (limma's normalizeQuantiles,
    // preprocessCore's normalize.quantiles; tied values share the mean of
    // their ranks' targets). normalize_counts(..., "quantile") turns its
    // sample rows into columns before calling this.
    let matrix: Vec<Vec<f64>> = match &args[0] {
        Value::Matrix(m) => (0..m.nrow).map(|i| m.row(i)).collect(),
        Value::Table(t) => t
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|v| matrix_cell(v, "quantile_normalize"))
                    .collect::<Result<Vec<f64>>>()
            })
            .collect::<Result<Vec<_>>>()?,
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::List(inner) => inner
                    .iter()
                    .map(|x| matrix_cell(x, "quantile_normalize"))
                    .collect::<Result<Vec<f64>>>(),
                _ => Ok(vec![matrix_cell(v, "quantile_normalize")?]),
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "quantile_norm() requires Table, Matrix or List of Lists, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    bl_core::bio_rows::same_width(&matrix, "quantile_norm")?;
    if matrix.is_empty() {
        return Ok(Value::List((vec![]).into()));
    }
    let n_rows = matrix.len();
    let n_cols = matrix[0].len();
    if n_cols == 0 {
        return Ok(Value::List(
            matrix
                .into_iter()
                .map(|r| Value::List(r.into_iter().map(Value::Float).collect::<Vec<_>>().into()))
                .collect::<Vec<_>>()
                .into(),
        ));
    }

    // Rank each column (0-based, average ties)
    // For each column j, get sorted order
    let mut ranks: Vec<Vec<f64>> = vec![vec![0.0; n_cols]; n_rows];
    let mut sorted_cols: Vec<Vec<f64>> = Vec::with_capacity(n_cols);

    for j in 0..n_cols {
        let mut col: Vec<(f64, usize)> = (0..n_rows).map(|i| (matrix[i][j], i)).collect();
        col.sort_by(|a, b| a.0.order(&b.0));
        let sorted_vals: Vec<f64> = col.iter().map(|(v, _)| *v).collect();
        sorted_cols.push(sorted_vals);

        // Assign average ranks for ties
        let mut i = 0;
        while i < n_rows {
            let mut j2 = i + 1;
            while j2 < n_rows && (col[j2].0 - col[i].0).abs() < 1e-12 {
                j2 += 1;
            }
            let avg_rank = (i + j2 - 1) as f64 / 2.0;
            for k in i..j2 {
                ranks[col[k].1][j] = avg_rank;
            }
            i = j2;
        }
    }

    // Compute row means across all sorted columns (target distribution)
    let target: Vec<f64> = (0..n_rows)
        .map(|i| sorted_cols.iter().map(|col| col[i]).sum::<f64>() / n_cols as f64)
        .collect();

    // Replace each value with the target at its rank
    let mut result: Vec<Vec<f64>> = vec![vec![0.0; n_cols]; n_rows];
    for i in 0..n_rows {
        for j in 0..n_cols {
            // An even number of ties has a rank between two targets, and takes
            // the mean of them, as in limma's normalizeQuantiles().
            let rank = ranks[i][j];
            result[i][j] = (target[rank.floor() as usize] + target[rank.ceil() as usize]) / 2.0;
        }
    }

    Ok(Value::List(
        result
            .into_iter()
            .map(|row| Value::List(row.into_iter().map(Value::Float).collect::<Vec<_>>().into()))
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_batch_correct(args: Vec<Value>) -> Result<Value> {
    // Extract matrix: rows=samples, cols=features
    let matrix: Vec<Vec<f64>> = match &args[0] {
        Value::Table(t) => t
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|v| matrix_cell(v, "batch_correct"))
                    .collect::<Result<Vec<f64>>>()
            })
            .collect::<Result<Vec<_>>>()?,
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::List(inner) => inner
                    .iter()
                    .map(|x| matrix_cell(x, "batch_correct"))
                    .collect::<Result<Vec<f64>>>(),
                _ => Ok(vec![matrix_cell(v, "batch_correct")?]),
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "batch_correct() requires Table or List of Lists, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    bl_core::bio_rows::same_width(&matrix, "batch_correct")?;

    // Extract batch labels as strings
    let batches: Vec<String> = match &args[1] {
        Value::List(items) => items.iter().map(|v| format!("{v}")).collect(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "batch_correct() batches must be a List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    if matrix.len() != batches.len() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "batch_correct() matrix rows and batches must have equal length",
            None,
        ));
    }
    if matrix.is_empty() {
        return Ok(Value::List((vec![]).into()));
    }
    let n_features = matrix[0].len();

    // Compute global mean per feature
    let global_mean: Vec<f64> = (0..n_features)
        .map(|j| matrix.iter().map(|row| row[j]).sum::<f64>() / matrix.len() as f64)
        .collect();

    // Group row indices by batch
    let mut batch_indices: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, b) in batches.iter().enumerate() {
        batch_indices.entry(b.clone()).or_default().push(i);
    }

    // Compute per-batch, per-feature means
    let mut batch_means: HashMap<String, Vec<f64>> = HashMap::new();
    for (batch, indices) in &batch_indices {
        let means: Vec<f64> = (0..n_features)
            .map(|j| indices.iter().map(|&i| matrix[i][j]).sum::<f64>() / indices.len() as f64)
            .collect();
        batch_means.insert(batch.clone(), means);
    }

    // Correct: subtract batch mean, add global mean
    let mut result: Vec<Vec<f64>> = matrix.clone();
    for (i, batch) in batches.iter().enumerate() {
        if let Some(bm) = batch_means.get(batch) {
            for j in 0..n_features {
                result[i][j] = matrix[i][j] - bm[j] + global_mean[j];
            }
        }
    }

    Ok(Value::List(
        result
            .into_iter()
            .map(|row| Value::List(row.into_iter().map(Value::Float).collect::<Vec<_>>().into()))
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_bootstrap(args: Vec<Value>) -> Result<Value> {
    let data = require_known_list(&args[0], "bootstrap")?;
    let statistic = require_str(&args[1], "bootstrap")?;
    let n_samples = crate::arguments::whole_or(args.get(2), 1000, "bootstrap", "n_samples")?;

    let n = data.len();
    if n == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "bootstrap() requires non-empty data",
            None,
        ));
    }

    // Compute statistic on a slice
    let compute_stat = |vals: &[f64], stat: &str| -> Result<f64> {
        match stat {
            "mean" => Ok(vals.iter().sum::<f64>() / vals.len() as f64),
            "median" => {
                let mut v = vals.to_vec();
                v.sort_by(|a, b| a.order(b));
                let mid = v.len() / 2;
                Ok(if v.len().is_multiple_of(2) { (v[mid - 1] + v[mid]) / 2.0 } else { v[mid] })
            }
            "sd" => {
                if vals.len() < 2 { return Ok(0.0); }
                let m = vals.iter().sum::<f64>() / vals.len() as f64;
                Ok((vals.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (vals.len() - 1) as f64).sqrt())
            }
            "var" => {
                if vals.len() < 2 { return Ok(0.0); }
                let m = vals.iter().sum::<f64>() / vals.len() as f64;
                Ok(vals.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (vals.len() - 1) as f64)
            }
            "sum" => Ok(vals.iter().sum()),
            "min" => Ok(vals.iter().cloned().fold(f64::INFINITY, f64::min)),
            "max" => Ok(vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max)),
            _ => Err(BioLangError::runtime(ErrorKind::TypeError,
                format!("bootstrap() unknown statistic '{stat}', expected: mean, median, sd, var, sum, min, max"),
                None)),
        }
    };

    let observed_stat = compute_stat(&data, statistic)?;
    let mut estimates: Vec<f64> = Vec::with_capacity(n_samples);

    for _ in 0..n_samples {
        let mut sample: Vec<f64> = Vec::with_capacity(n);
        for _ in 0..n {
            let idx = (xorshift_f64() * n as f64) as usize;
            sample.push(data[idx.min(n - 1)]);
        }
        estimates.push(compute_stat(&sample, statistic)?);
    }

    let mean_est = estimates.iter().sum::<f64>() / n_samples as f64;
    let se = {
        let var = estimates
            .iter()
            .map(|&e| (e - mean_est).powi(2))
            .sum::<f64>()
            / (n_samples - 1).max(1) as f64;
        var.sqrt()
    };

    let mut sorted_est = estimates.clone();
    sorted_est.sort_by(|a, b| a.order(b));
    let ci_lower = sorted_est[(0.025 * n_samples as f64) as usize];
    let ci_upper = sorted_est[((0.975 * n_samples as f64) as usize).min(n_samples - 1)];

    Ok(make_record(vec![
        ("mean", Value::Float(mean_est)),
        ("se", Value::Float(se)),
        ("ci_95_lower", Value::Float(ci_lower)),
        ("ci_95_upper", Value::Float(ci_upper)),
        ("observed", Value::Float(observed_stat)),
        ("n_samples", Value::Int(n_samples as i64)),
        (
            "estimates",
            Value::List(
                estimates
                    .into_iter()
                    .map(Value::Float)
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ),
    ]))
}

fn builtin_permutation_test(args: Vec<Value>) -> Result<Value> {
    let a = require_known_list(&args[0], "permutation_test")?;
    let b = require_known_list(&args[1], "permutation_test")?;
    let statistic = require_str(&args[2], "permutation_test")?;
    let n_perms = crate::arguments::whole_or(args.get(3), 10000, "permutation_test", "n_perms")?;

    let na = a.len();
    let nb = b.len();
    if na == 0 || nb == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "permutation_test() requires non-empty groups",
            None,
        ));
    }

    // Compute observed statistic
    let compute_stat = |va: &[f64], vb: &[f64], stat: &str| -> Result<f64> {
        match stat {
            "mean_diff" => {
                let ma = va.iter().sum::<f64>() / va.len() as f64;
                let mb = vb.iter().sum::<f64>() / vb.len() as f64;
                Ok(ma - mb)
            }
            "median_diff" => {
                let mut sa = va.to_vec();
                let mut sb = vb.to_vec();
                sa.sort_by(|x, y| x.order(y));
                sb.sort_by(|x, y| x.order(y));
                let med = |v: &[f64]| -> f64 {
                    let m = v.len() / 2;
                    if v.len().is_multiple_of(2) { (v[m-1] + v[m]) / 2.0 } else { v[m] }
                };
                Ok(med(&sa) - med(&sb))
            }
            "ks" => {
                // KS statistic: max |F_a(x) - F_b(x)|
                let mut combined: Vec<f64> = va.iter().chain(vb.iter()).copied().collect();
                combined.sort_by(|x, y| x.order(y));
                combined.dedup_by(|x, y| (*x - *y).abs() < 1e-15);
                let mut max_d = 0.0f64;
                for &t in &combined {
                    let fa = va.iter().filter(|&&x| x <= t).count() as f64 / va.len() as f64;
                    let fb = vb.iter().filter(|&&x| x <= t).count() as f64 / vb.len() as f64;
                    max_d = max_d.max((fa - fb).abs());
                }
                Ok(max_d)
            }
            "t" => {
                let na = va.len() as f64;
                let nb = vb.len() as f64;
                let ma = va.iter().sum::<f64>() / na;
                let mb = vb.iter().sum::<f64>() / nb;
                let va_var = va.iter().map(|&x| (x - ma).powi(2)).sum::<f64>() / (na - 1.0).max(1.0);
                let vb_var = vb.iter().map(|&x| (x - mb).powi(2)).sum::<f64>() / (nb - 1.0).max(1.0);
                let se = (va_var / na + vb_var / nb).sqrt().max(1e-15);
                Ok((ma - mb) / se)
            }
            _ => Err(BioLangError::runtime(ErrorKind::TypeError,
                format!("permutation_test() unknown statistic '{stat}', expected: mean_diff, median_diff, ks, t"),
                None)),
        }
    };

    let observed = compute_stat(&a, &b, statistic)?;

    // Build combined array and permute
    let mut combined: Vec<f64> = a.iter().chain(b.iter()).copied().collect();
    let total = combined.len();
    let mut count_extreme = 0usize;

    for _ in 0..n_perms {
        // Fisher-Yates shuffle
        for i in (1..total).rev() {
            let j = (xorshift_f64() * (i + 1) as f64) as usize;
            let j = j.min(i);
            combined.swap(i, j);
        }
        let perm_a = &combined[..na];
        let perm_b = &combined[na..];
        let perm_stat = compute_stat(perm_a, perm_b, statistic)?;
        if perm_stat.abs() >= observed.abs() {
            count_extreme += 1;
        }
    }

    let p_value = count_extreme as f64 / n_perms as f64;

    Ok(make_record(vec![
        ("observed_statistic", Value::Float(observed)),
        ("p_value", Value::Float(p_value)),
        ("n_permutations", Value::Int(n_perms as i64)),
    ]))
}

fn builtin_power_analysis(args: Vec<Value>) -> Result<Value> {
    // Positional: power_analysis(effect_size, alpha, power?, n?)
    // effect_size is always first, alpha second; then optionally power, n
    // If a value is Nil we solve for it
    if args.len() < 2 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "power_analysis() requires at least effect_size and alpha",
            None,
        ));
    }

    let effect_size = require_num(&args[0], "power_analysis")?;
    let alpha = require_num(&args[1], "power_analysis")?;

    let power_arg = if args.len() > 2 {
        args[2].clone()
    } else {
        Value::Nil
    };
    let n_arg = if args.len() > 3 {
        args[3].clone()
    } else {
        Value::Nil
    };

    if effect_size <= 0.0 {
        return Err(BioLangError::type_error(
            "power_analysis() effect_size must be positive",
            None,
        ));
    }
    if alpha <= 0.0 || alpha >= 1.0 {
        return Err(BioLangError::type_error(
            "power_analysis() alpha must be in (0,1)",
            None,
        ));
    }

    match (&power_arg, &n_arg) {
        // power is nil: compute n
        (Value::Nil, _) | (_, _) if matches!(n_arg, Value::Nil) => {
            // Compute n from power (default 0.8 if not given)
            let power = match &power_arg {
                Value::Nil => 0.80,
                v => to_f64(v).unwrap_or(0.80),
            };
            if power <= 0.0 || power >= 1.0 {
                return Err(BioLangError::type_error(
                    "power_analysis() power must be in (0,1)",
                    None,
                ));
            }
            // The same noncentral-t calculation as power_t_test(). The normal
            // approximation used here before asked for one subject per
            // group too few at the usual settings (63 where the answer is 64).
            let exact = builtin_power_t_test(vec![
                Value::Float(effect_size),
                Value::Float(alpha),
                Value::Float(power),
            ])?;
            let n = match &exact {
                Value::Record(fields) => fields.get("n").and_then(to_f64).unwrap_or(f64::NAN),
                _ => f64::NAN,
            } as i64;
            Ok(make_record(vec![
                ("effect_size", Value::Float(effect_size)),
                ("alpha", Value::Float(alpha)),
                ("power", Value::Float(power)),
                ("n", Value::Int(n)),
                (
                    "note",
                    Value::Str("n is per group (two-sample t-test)".into()),
                ),
            ]))
        }
        _ => {
            // n is given, compute achieved power
            let n = to_f64(&n_arg).unwrap_or(1.0);
            if n < 1.0 {
                return Err(BioLangError::type_error(
                    "power_analysis() n must be >= 1",
                    None,
                ));
            }
            let exact = builtin_power_t_test(vec![
                Value::Float(effect_size),
                Value::Float(alpha),
                Value::Float(0.8),
                make_record(vec![("n", Value::Float(n))]),
            ])?;
            let power = match &exact {
                Value::Record(fields) => fields.get("power").and_then(to_f64).unwrap_or(f64::NAN),
                _ => f64::NAN,
            };
            Ok(make_record(vec![
                ("effect_size", Value::Float(effect_size)),
                ("alpha", Value::Float(alpha)),
                ("power", Value::Float(power)),
                ("n", Value::Int(n as i64)),
                (
                    "note",
                    Value::Str("power is achieved power for given n (two-sample t-test)".into()),
                ),
            ]))
        }
    }
}

fn builtin_meta_analysis(args: Vec<Value>) -> Result<Value> {
    let effects = require_num_list(&args[0], "meta_analysis")?;
    let variances = require_num_list(&args[1], "meta_analysis")?;
    let method = if args.len() > 2 {
        require_str(&args[2], "meta_analysis")?.to_string()
    } else {
        "fixed".to_string()
    };

    if effects.len() != variances.len() || effects.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "meta_analysis() effects and variances must be equal-length non-empty lists",
            None,
        ));
    }
    if variances.iter().any(|&v| v <= 0.0) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "meta_analysis() all variances must be positive",
            None,
        ));
    }

    let k = effects.len();
    let df = (k - 1) as f64;

    // Fixed-effects weights
    let w: Vec<f64> = variances.iter().map(|&v| 1.0 / v).collect();
    let w_sum: f64 = w.iter().sum();
    let pooled_fixed = w
        .iter()
        .zip(effects.iter())
        .map(|(&wi, &ei)| wi * ei)
        .sum::<f64>()
        / w_sum;

    // Q statistic
    let q_stat: f64 = w
        .iter()
        .zip(effects.iter())
        .map(|(&wi, &ei)| wi * (ei - pooled_fixed).powi(2))
        .sum();
    let p_q = bl_core::bio_core::stats_ops::chi_square_sf(q_stat, df as usize);
    let i_squared = ((q_stat - df) / q_stat * 100.0).max(0.0);

    let (pooled_effect, pooled_se, tau_squared) = match method.as_str() {
        "random" => {
            // DerSimonian-Laird tau^2
            let w_sq_sum: f64 = w.iter().map(|&wi| wi * wi).sum();
            let tau2 = ((q_stat - df) / (w_sum - w_sq_sum / w_sum)).max(0.0);

            // Adjusted weights
            let w_adj: Vec<f64> = variances.iter().map(|&v| 1.0 / (v + tau2)).collect();
            let w_adj_sum: f64 = w_adj.iter().sum();
            let pooled = w_adj
                .iter()
                .zip(effects.iter())
                .map(|(&wi, &ei)| wi * ei)
                .sum::<f64>()
                / w_adj_sum;
            let se = (1.0 / w_adj_sum).sqrt();
            (pooled, se, tau2)
        }
        _ => {
            // Fixed effects
            let se = (1.0 / w_sum).sqrt();
            (pooled_fixed, se, 0.0)
        }
    };

    let z = 1.959964; // z_0.975 for 95% CI
    let ci_lower = pooled_effect - z * pooled_se;
    let ci_upper = pooled_effect + z * pooled_se;

    Ok(make_record(vec![
        ("pooled_effect", Value::Float(pooled_effect)),
        ("se", Value::Float(pooled_se)),
        ("ci_lower", Value::Float(ci_lower)),
        ("ci_upper", Value::Float(ci_upper)),
        ("q_stat", Value::Float(q_stat)),
        ("p_q", Value::Float(p_q)),
        ("i_squared", Value::Float(i_squared)),
        ("tau_squared", Value::Float(tau_squared)),
        ("n_studies", Value::Int(k as i64)),
    ]))
}

/// The copies of the alternative allele that each person has; NaN where that
/// is not known.
fn ld_genotypes(given: &Value, at: usize) -> Result<Vec<f64>> {
    let wrong = || {
        BioLangError::type_error(
            format!("ld_decay() variant[{at}]: 'genotypes' must be a List of 0, 1, 2 and nil"),
            None,
        )
    };
    let Value::List(items) = given else {
        return Err(wrong());
    };
    let copies = |item: &Value| match item {
        Value::Nil => Ok(f64::NAN),
        other => match to_f64(other) {
            Some(copies) if [0.0, 1.0, 2.0].contains(&copies) => Ok(copies),
            _ => Err(wrong()),
        },
    };
    items.iter().map(copies).collect()
}

/// r² over those who have both numbers, or None when one does not vary.
fn squared_correlation(a: &[f64], b: &[f64]) -> Option<f64> {
    let both = || {
        let pairs = a.iter().zip(b);
        pairs.filter(|(x, y)| !x.is_nan() && !y.is_nan())
    };
    let n = both().count() as f64;
    let (sum_a, sum_b) = both().fold((0.0, 0.0), |(s, t), (x, y)| (s + x, t + y));
    let (mean_a, mean_b) = (sum_a / n, sum_b / n);
    let (mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0);
    for (x, y) in both() {
        aa += (x - mean_a) * (x - mean_a);
        bb += (y - mean_b) * (y - mean_b);
        ab += (x - mean_a) * (y - mean_b);
    }
    (aa > 1e-12 && bb > 1e-12).then(|| ab * ab / (aa * bb))
}

/// ld_decay(variants, window_bp?) — Linkage disequilibrium decay.
/// variants: List<Record{pos:Int, genotypes:List<0|1|2|nil>}>, of which r² is
/// measured, or List<Record{pos:Int, freq:Float}>, which only says how large
/// it can be.
/// window_bp defaults to 1_000_000.
/// Returns List<Record{distance:Float, r2_mean:Float, n_pairs:Int}> (10 bins).
fn builtin_ld_decay(args: Vec<Value>) -> Result<Value> {
    let window_bp = if args.len() >= 2 {
        require_num(&args[1], "ld_decay")?
    } else {
        1_000_000.0
    };

    let items = match &args[0] {
        Value::List(v) => v,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "ld_decay() requires List of Records, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    struct Snp {
        pos: f64,
        freq: f64,
        genotypes: Option<Vec<f64>>,
    }

    let mut snps: Vec<Snp> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        match item {
            Value::Record(map) => {
                let pos = map.get("pos").and_then(to_f64).ok_or_else(|| {
                    BioLangError::type_error(
                        format!("ld_decay() variant[{i}] missing numeric 'pos' field"),
                        None,
                    )
                })?;
                let genotypes = map.get("genotypes").map(|given| ld_genotypes(given, i));
                let genotypes = genotypes.transpose()?;
                if let (Some(now), Some(first)) = (&genotypes, snps.first()) {
                    let people = first.genotypes.as_ref().map_or(now.len(), Vec::len);
                    if now.len() != people {
                        return Err(BioLangError::type_error(
                            format!(
                                "ld_decay() variant[{i}] has {} genotypes, and the first has {people}",
                                now.len()
                            ),
                            None,
                        ));
                    }
                }
                let freq = map.get("freq").and_then(to_f64);
                if genotypes.is_none() && freq.is_none() {
                    return Err(BioLangError::type_error(
                        format!("ld_decay() variant[{i}] has neither 'genotypes' nor a numeric 'freq' field"),
                        None,
                    ));
                }
                snps.push(Snp {
                    pos,
                    freq: freq.unwrap_or(f64::NAN),
                    genotypes,
                });
            }
            other => {
                return Err(BioLangError::type_error(
                    format!(
                        "ld_decay() variant[{i}] must be a Record, got {}",
                        other.type_of()
                    ),
                    None,
                ))
            }
        }
    }

    if let Some(i) = snps
        .iter()
        .position(|snp| snp.genotypes.is_some() != snps[0].genotypes.is_some())
    {
        return Err(BioLangError::type_error(
            format!("ld_decay() variant[{i}] and the first do not both have 'genotypes'"),
            None,
        ));
    }

    // Bin distances into 10 equal bins across [0, window_bp]
    let n_bins = 10usize;
    let bin_width = window_bp / n_bins as f64;
    let mut bin_r2_sums = vec![0.0f64; n_bins];
    let mut bin_counts = vec![0usize; n_bins];

    let n = snps.len();
    for i in 0..n {
        for j in (i + 1)..n {
            let dist = (snps[j].pos - snps[i].pos).abs();
            if dist > window_bp {
                continue;
            }
            let bin_idx = ((dist / bin_width) as usize).min(n_bins - 1);
            if let (Some(a), Some(b)) = (&snps[i].genotypes, &snps[j].genotypes) {
                // A variant that does not vary is linked to nothing: no pair.
                if let Some(r2) = squared_correlation(a, b) {
                    bin_r2_sums[bin_idx] += r2;
                    bin_counts[bin_idx] += 1;
                }
                continue;
            }
            let p1 = snps[i].freq;
            let p2 = snps[j].freq;
            // Upper-bound r² estimate via D_max²/(p1*q1*p2*q2)
            let q1 = 1.0 - p1;
            let q2 = 1.0 - p2;
            let denom = p1 * q1 * p2 * q2;
            let r2 = if denom < 1e-15 {
                0.0
            } else {
                // D_max = min(p_min*(1-p_max), (1-p_min)*p_max) where p_min=min(p1,p2)
                let p_min = p1.min(p2);
                let p_max = p1.max(p2);
                let d_max = (p_min * (1.0 - p_max)).min((1.0 - p_min) * p_max);
                (d_max * d_max / denom).min(1.0)
            };
            bin_r2_sums[bin_idx] += r2;
            bin_counts[bin_idx] += 1;
        }
    }

    // Build output: one record per bin, using the bin midpoint as distance
    let result: Vec<Value> = (0..n_bins)
        .map(|b| {
            let distance = (b as f64 + 0.5) * bin_width;
            let n_pairs = bin_counts[b];
            let r2_mean = if n_pairs == 0 {
                0.0
            } else {
                bin_r2_sums[b] / n_pairs as f64
            };
            make_record(vec![
                ("distance", Value::Float(distance)),
                ("r2_mean", Value::Float(r2_mean)),
                ("n_pairs", Value::Int(n_pairs as i64)),
            ])
        })
        .collect();

    Ok(Value::List((result).into()))
}

// ── normalize_counts ─────────────────────────────────────────────

// normalize_counts(matrix_or_list, method, options?)
// method: "tpm", "rpkm", "cpm", "quantile", "total", "zscore", "log1p"
// For "tpm"/"rpkm": requires options record or list with gene lengths
// Returns List<List<Float>>
fn builtin_normalize_counts(args: Vec<Value>) -> Result<Value> {
    const FUNC: &str = "normalize_counts";
    let method = require_str(&args[1], FUNC)?;
    let invalid = |message: String| BioLangError::runtime(ErrorKind::TypeError, message, None);
    // One sample may be a plain list of its counts, and gives a list back.
    let single = matches!(&args[0], Value::List(items)
        if items.first().is_some_and(|item| to_f64(item).is_some()));
    let samples = if single {
        vec![require_num_list(&args[0], FUNC)?]
    } else {
        require_matrix_from_value(&args[0], FUNC)?
    };
    bl_core::bio_rows::same_width(&samples, FUNC)?;

    let rows = |values: Vec<Vec<f64>>| {
        let mut rows = values
            .into_iter()
            .map(|row| Value::List(row.into_iter().map(Value::Float).collect::<Vec<_>>().into()));
        match rows.next() {
            Some(row) if single => row,
            first => Value::List(first.into_iter().chain(rows).collect::<Vec<_>>().into()),
        }
    };
    let scaled_to = |row: &[f64], target: f64| -> Vec<f64> {
        let total: f64 = row.iter().sum();
        let scale = if total > 0.0 { target / total } else { 1.0 };
        row.iter().map(|value| value * scale).collect()
    };
    let per_kilobase = || -> Result<Vec<Vec<f64>>> {
        let lengths = match args.get(2) {
            Some(Value::Record(options) | Value::Map(options)) => options.get("lengths"),
            given => given,
        };
        let Some(lengths) = lengths else {
            return Err(invalid(format!(
                "{FUNC}() needs the gene lengths for {method}: {{lengths: [...]}}"
            )));
        };
        let lengths = require_num_list(lengths, FUNC)?;
        if let Some(at) = lengths.iter().position(|&l| !(l > 0.0 && l.is_finite())) {
            return Err(invalid(format!("{FUNC}(): length {at} is not above 0")));
        }
        if let Some(row) = samples.iter().find(|row| row.len() != lengths.len()) {
            return Err(invalid(format!(
                "{FUNC}() got {} lengths for {} genes; each row is a sample, and each column a gene",
                lengths.len(),
                row.len()
            )));
        }
        let divide = |row: &Vec<f64>| {
            let pairs = row.iter().zip(&lengths);
            pairs
                .map(|(count, length)| count / (length / 1e3))
                .collect()
        };
        Ok(samples.iter().map(divide).collect())
    };

    Ok(rows(match method {
        "tpm" => per_kilobase()?
            .iter()
            .map(|row| scaled_to(row, 1e6))
            .collect(),
        "rpkm" => {
            let totals = samples.iter().map(|row| row.iter().sum::<f64>());
            let scaled = per_kilobase()?.into_iter().zip(totals);
            scaled
                .map(|(row, total)| {
                    let scale = if total > 0.0 { 1e6 / total } else { 1.0 };
                    row.into_iter().map(|value| value * scale).collect()
                })
                .collect()
        }
        "cpm" => samples.iter().map(|row| scaled_to(row, 1e6)).collect(),
        "total" => samples.iter().map(|row| scaled_to(row, 1e4)).collect(),
        "log1p" => {
            let logs = |row: &Vec<f64>| row.iter().map(|value| value.ln_1p()).collect();
            samples.iter().map(logs).collect()
        }
        "quantile" => {
            // quantile_norm() has its samples in the columns.
            let turned = |rows: &[Vec<f64>]| -> Vec<Vec<f64>> {
                let width = rows.first().map_or(0, Vec::len);
                (0..width)
                    .map(|column| rows.iter().map(|row| row[column]).collect())
                    .collect()
            };
            let columns = Value::List(
                turned(&samples)
                    .into_iter()
                    .map(|row| Value::List(row.into_iter().map(Value::Float).collect::<Vec<_>>().into()))
                    .collect::<Vec<_>>()
                    .into(),
            );
            let same = builtin_quantile_norm(vec![columns])?;
            turned(&require_matrix_from_value(&same, FUNC)?)
        }
        "zscore" | "z" => {
            let mut scored = Vec::with_capacity(samples.len());
            for row in &samples {
                let row = Value::List(row.iter().copied().map(Value::Float).collect::<Vec<_>>().into());
                let scores = builtin_normalize(vec![row, Value::Str("zscore".to_string())])?;
                scored.push(require_num_list(&scores, FUNC)?);
            }
            scored
        }
        _ => {
            return Err(invalid(format!(
                "{FUNC}() unknown method '{method}'. Valid: tpm, rpkm, cpm, total, quantile, log1p, zscore"
            )))
        }
    }))
}

fn require_matrix_from_value(val: &Value, func: &str) -> Result<Vec<Vec<f64>>> {
    match val {
        Value::List(rows) => rows
            .iter()
            .enumerate()
            .map(|(i, row)| match row {
                Value::List(cells) => cells
                    .iter()
                    .map(|v| {
                        to_f64(v).ok_or_else(|| {
                            BioLangError::type_error(
                                format!("{func}() row {i} must contain numbers"),
                                None,
                            )
                        })
                    })
                    .collect(),
                _ => Err(BioLangError::type_error(
                    format!("{func}() requires List<List>, row {i} is not a list"),
                    None,
                )),
            })
            .collect(),
        Value::Table(t) => t
            .rows
            .iter()
            .map(|row| row.iter().map(|v| matrix_cell(v, func)).collect())
            .collect(),
        Value::Matrix(m) => Ok((0..m.nrow).map(|i| m.row(i)).collect()),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires List<List>, Matrix or Table, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

// ── Combinatorics, search and ordering ───────────────────────────
//
// Every one of these was written by hand in the example packs, several of them
// more than once: factorial in five files, choose in three, a permutation
// generator and a subsequence test in two each. They are small enough that
// rewriting them is easy and just often enough that nobody should have to.

/// Largest n whose factorial fits in an i64. 21! overflows.
const FACTORIAL_INT_LIMIT: i64 = 20;

fn builtin_factorial(args: Vec<Value>) -> Result<Value> {
    let n = require_int(&args[0], "factorial")?;
    if n < 0 {
        return Err(BioLangError::type_error(
            format!("factorial() requires a non-negative Int, got {n}"),
            None,
        ));
    }
    // Exact while it fits, then float. Combinatorics problems routinely ask for
    // counts past 20!, and refusing them would be less useful than losing the
    // low digits — but an exact answer is worth keeping while one is available.
    if n <= FACTORIAL_INT_LIMIT {
        Ok(Value::Int((1..=n).product()))
    } else if n > 170 {
        // 171! is past the largest number a Float holds.
        Ok(Value::Float(f64::INFINITY))
    } else {
        Ok(Value::Float((1..=n).map(|i| i as f64).product()))
    }
}

fn builtin_choose(args: Vec<Value>) -> Result<Value> {
    let n = require_int(&args[0], "choose")?;
    let k = require_int(&args[1], "choose")?;
    if n < 0 || k < 0 {
        return Err(BioLangError::type_error(
            format!("choose() requires non-negative Ints, got {n} and {k}"),
            None,
        ));
    }
    if k > n {
        return Ok(Value::Int(0));
    }
    // Multiplied and divided in step, and against the smaller of k and n-k, so
    // the running value stays near the answer instead of building n! first and
    // overflowing on inputs whose result is small. The division is exact at
    // every step: a product of j consecutive integers is always divisible by j!.
    //
    // Widening to i128 raised the ceiling but did not remove it. i128 tops out
    // near 1.7e38 and choose(300, 40) is 9.79e49, so the multiply itself
    // overflowed - panicking in debug builds and, because the workspace sets no
    // overflow-checks in release, wrapping silently in the shipped binary. It
    // returned 3.457e36 for that input: wrong by thirteen orders of magnitude,
    // with no error. Detect the overflow and finish in logs instead.
    let k = k.min(n - k);
    let mut result: i128 = 1;
    let mut exact = true;
    for i in 0..k {
        match result.checked_mul((n - i) as i128) {
            Some(product) => result = product / (i + 1) as i128,
            None => {
                exact = false;
                break;
            }
        }
    }

    if !exact {
        // ln C(n,k) = ln n! - ln k! - ln (n-k)!, summed rather than multiplied
        // so nothing overflows on the way. Loses the low digits, which is the
        // best available answer once the value exceeds i128.
        let ln_factorial = |m: i64| bl_core::bio_core::stats_ops::ln_gamma(m as f64 + 1.0);
        // For a small k next to a large n the factorials of n are nearly equal
        // and their difference has no digits left, so multiply in logs.
        let ln_choose = if k <= 100_000 {
            (0..k)
                .map(|i| ((n - i) as f64).ln() - ((i + 1) as f64).ln())
                .sum()
        } else {
            ln_factorial(n) - ln_factorial(k) - ln_factorial(n - k)
        };
        return Ok(Value::Float(ln_choose.exp()));
    }

    match i64::try_from(result) {
        Ok(value) => Ok(Value::Int(value)),
        Err(_) => Ok(Value::Float(result as f64)),
    }
}

fn builtin_permutations(args: Vec<Value>) -> Result<Value> {
    let items = match &args[0] {
        Value::List(items) => items.as_ref().clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("permutations() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };
    // n! grows fast enough that a slip here means an unresponsive session rather
    // than an error, so it is refused rather than attempted.
    if items.len() > 10 {
        return Err(BioLangError::type_error(
            format!(
                "permutations() of {} items would be {}! results — too many to build",
                items.len(),
                items.len()
            ),
            None,
        ));
    }

    let mut out: Vec<Value> = Vec::new();
    let mut current: Vec<Value> = Vec::with_capacity(items.len());
    let mut used = vec![false; items.len()];
    permute(&items, &mut used, &mut current, &mut out);
    Ok(Value::List(std::sync::Arc::new(out)))
}

fn permute(items: &[Value], used: &mut Vec<bool>, current: &mut Vec<Value>, out: &mut Vec<Value>) {
    if current.len() == items.len() {
        out.push(Value::List(std::sync::Arc::new(current.clone())));
        return;
    }
    for i in 0..items.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        current.push(items[i].clone());
        permute(items, used, current, out);
        current.pop();
        used[i] = false;
    }
}

fn builtin_is_subsequence(args: Vec<Value>) -> Result<Value> {
    let needle = require_str(&args[0], "is_subsequence")?;
    let haystack = require_str(&args[1], "is_subsequence")?;
    // Subsequence, not substring: the characters must appear in order but need
    // not be adjacent, which is what the spliced-motif problems ask for.
    let mut chars = haystack.chars();
    let found = needle.chars().all(|want| chars.any(|have| have == want));
    Ok(Value::Bool(found))
}

fn builtin_lcs(args: Vec<Value>) -> Result<Value> {
    let a: Vec<char> = require_str(&args[0], "lcs")?.chars().collect();
    let b: Vec<char> = require_str(&args[1], "lcs")?.chars().collect();

    // The usual table, then walked backwards to recover one longest common
    // subsequence. There is generally more than one and this returns the one
    // that prefers characters earlier in `a`.
    let mut table = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            table[i][j] = if a[i - 1] == b[j - 1] {
                table[i - 1][j - 1] + 1
            } else {
                table[i - 1][j].max(table[i][j - 1])
            };
        }
    }

    let mut out: Vec<char> = Vec::with_capacity(table[a.len()][b.len()]);
    let (mut i, mut j) = (a.len(), b.len());
    while i > 0 && j > 0 {
        if a[i - 1] == b[j - 1] {
            out.push(a[i - 1]);
            i -= 1;
            j -= 1;
        } else if table[i - 1][j] >= table[i][j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out.reverse();
    Ok(Value::Str(out.into_iter().collect()))
}

fn builtin_binary_search(args: Vec<Value>) -> Result<Value> {
    let items = match &args[0] {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!("binary_search() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };
    let key = require_num(&args[1], "binary_search")?;
    // Returns -1 when absent, as index_of and find_index do. The list must
    // already be sorted; an unsorted one gives a meaningless answer rather than
    // an error, which is the usual bargain for a binary search.
    let (mut lo, mut hi) = (0i64, items.len() as i64 - 1);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let value = require_num(&items[mid as usize], "binary_search")?;
        if value == key {
            return Ok(Value::Int(mid));
        } else if value < key {
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    Ok(Value::Int(-1))
}

fn extreme_index(args: Vec<Value>, func: &str, want_min: bool) -> Result<Value> {
    // An empty list is an error, not -1: require_num_list rejects it, as it does
    // for mean and the rest of this module, and one convention beats two.
    let nums = require_num_list(&args[0], func)?;
    // First position wins a tie, so the answer is stable and matches what a
    // hand-written scan with a strict comparison produces.
    let mut best = 0usize;
    for (i, &value) in nums.iter().enumerate() {
        let better = if want_min {
            value < nums[best]
        } else {
            value > nums[best]
        };
        if better {
            best = i;
        }
    }
    Ok(Value::Int(best as i64))
}

fn builtin_argmin(args: Vec<Value>) -> Result<Value> {
    extreme_index(args, "argmin", true)
}

fn builtin_argmax(args: Vec<Value>) -> Result<Value> {
    extreme_index(args, "argmax", false)
}

// ── List helpers ─────────────────────────────────────────────────

fn builtin_swap(args: Vec<Value>) -> Result<Value> {
    let items = match &args[0] {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!("swap() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };
    let i = require_int(&args[1], "swap")?;
    let j = require_int(&args[2], "swap")?;
    let len = items.len() as i64;
    if i < 0 || j < 0 || i >= len || j >= len {
        return Err(BioLangError::runtime(
            bl_core::error::ErrorKind::IndexOutOfBounds,
            format!("swap(): index {i} or {j} is out of bounds for a list of length {len}"),
            None,
        ));
    }
    let mut out = items.as_ref().clone();
    out.swap(i as usize, j as usize);
    Ok(Value::List(std::sync::Arc::new(out)))
}

/// Score one residue pair against a substitution matrix.
///
/// `score_matrix("blosum62")` has been available for a while, but nothing could
/// read a pair out of it, so every alignment example that wanted BLOSUM62 wrote
/// the same two helpers: find a residue's row, then index `data` by row times
/// width plus column. Four files carried both.
fn builtin_substitution_score(args: Vec<Value>) -> Result<Value> {
    let matrix = match &args[0] {
        Value::Matrix(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "substitution_score() requires a Matrix from score_matrix(), got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let a = require_str(&args[1], "substitution_score")?;
    let b = require_str(&args[2], "substitution_score")?;

    let names = matrix.row_names.as_ref().ok_or_else(|| {
        BioLangError::type_error(
            String::from(
                "substitution_score() needs a matrix with row names, as score_matrix() returns",
            ),
            None,
        )
    })?;

    // Residues are looked up by name rather than by position, so the caller does
    // not have to know the matrix's ordering — which differs between matrices.
    let find = |residue: &str| -> Result<usize> {
        names
            .iter()
            .position(|name| name.eq_ignore_ascii_case(residue))
            .ok_or_else(|| {
                BioLangError::type_error(
                    format!("substitution_score(): '{residue}' is not in this matrix"),
                    None,
                )
            })
    };
    let (row, col) = (find(a)?, find(b)?);

    Ok(Value::Float(matrix.data[row * matrix.ncol + col]))
}

// ── Suffix structures ────────────────────────────────────────────
//
// The Textbook Track named suffix structures as one of three things BioLang
// could not do, and four Stronghold problems wait on the same gap. Positions
// are 0-based and no sentinel is added: Rosalind's inputs carry their own `$`,
// and inventing one here would shift every answer by one.

fn require_text(value: &Value, func: &str) -> Result<String> {
    match value {
        Value::Str(s) => Ok(s.clone()),
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => Ok(seq.data.clone()),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Str or a sequence, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

fn builtin_suffix_array(args: Vec<Value>) -> Result<Value> {
    let text = require_text(&args[0], "suffix_array")?;
    let sa = bl_core::bio_core::suffix::suffix_array(&text);
    Ok(Value::List(std::sync::Arc::new(
        sa.into_iter().map(|i| Value::Int(i as i64)).collect(),
    )))
}

fn builtin_lcp_array(args: Vec<Value>) -> Result<Value> {
    let text = require_text(&args[0], "lcp_array")?;
    // The suffix array is computed here rather than taken as an argument, so a
    // caller cannot pass one belonging to a different string and get an answer
    // that looks reasonable and is nonsense.
    let sa = bl_core::bio_core::suffix::suffix_array(&text);
    let lcp = bl_core::bio_core::suffix::lcp_array(&text, &sa);
    Ok(Value::List(std::sync::Arc::new(
        lcp.into_iter().map(|n| Value::Int(n as i64)).collect(),
    )))
}

#[cfg(test)]
mod option_rejection_tests {
    use super::*;
    use std::sync::Arc;

    // An option a builtin does not read used to be dropped in silence, which
    // is the worst way to be wrong: the call reads as deliberate and correct
    // and answers a different question. `ttest(a, b, {welch: true})` returned
    // the pooled-variance result with nothing to say the request had gone
    // nowhere -- and Welch was available the whole time, as
    // `{variance: "welch"}`.

    fn numbers(values: &[f64]) -> Value {
        Value::List(Arc::new(values.iter().copied().map(Value::Float).collect()))
    }

    fn record(pairs: &[(&str, Value)]) -> Value {
        Value::Record(Arc::new(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect(),
        ))
    }

    fn groups() -> (Value, Value) {
        (
            numbers(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]),
            numbers(&[20.0, 5.0, 35.0, 1.0, 40.0, 12.0, 28.0, 3.0, 50.0, 18.0]),
        )
    }

    fn ttest(options: Option<Value>) -> Result<Value> {
        let (a, b) = groups();
        let mut args = vec![a, b];
        if let Some(options) = options {
            args.push(options);
        }
        call_stats_builtin("ttest", args)
    }

    fn field(result: &Value, name: &str) -> String {
        match result {
            Value::Record(fields) => format!("{:?}", fields.get(name).expect("field")),
            other => panic!("expected a Record, got {other:?}"),
        }
    }

    #[test]
    fn an_option_the_builtin_does_not_read_is_refused() {
        let error = ttest(Some(record(&[("welch", Value::Bool(true))])))
            .expect_err("welch is not an option ttest reads");
        let message = error.to_string();
        assert!(
            message.contains("'welch'"),
            "the message should name the option: {message}"
        );
        assert!(
            message.contains("'variance'"),
            "and list what is accepted: {message}"
        );
        // And no guess: "welch" is not a misspelling of anything ttest reads,
        // and a wrong suggestion sends someone down a blind alley that costs
        // more than the silence it replaced.
        assert!(
            !message.contains("did you mean"),
            "guessed at an option nothing resembles: {message}"
        );
    }

    #[test]
    fn a_near_miss_gets_the_name_it_probably_meant() {
        let error = ttest(Some(record(&[("varianse", Value::Str("welch".into()))])))
            .expect_err("a typo is still not an option");
        assert!(
            error.to_string().contains("did you mean 'variance'?"),
            "no suggestion: {error}"
        );
    }

    #[test]
    fn the_option_that_does_exist_still_works() {
        // The point of refusing the others: this is the spelling that works,
        // and the pooled test really is a different test rather than a
        // different label. Welch is the default, as in R.
        let default = ttest(None).expect("no options is fine");
        let welch = ttest(Some(record(&[("variance", Value::Str("welch".into()))])))
            .expect("variance is an option ttest reads");
        let pooled = ttest(Some(record(&[("variance", Value::Str("pooled".into()))]))).unwrap();
        assert_eq!(field(&default, "method"), field(&welch, "method"));
        assert_eq!(field(&default, "p_value"), field(&welch, "p_value"));
        assert_ne!(field(&pooled, "p_value"), field(&welch, "p_value"));
        assert_ne!(field(&pooled, "df"), field(&welch, "df"));
    }

    #[test]
    fn the_accepted_keys_differ_from_builtin_to_builtin() {
        // `anova` reads neither `alternative` nor `confidence`. Accepting them
        // everywhere would be easier and would put the silence straight back.
        let groups = Value::List(Arc::new(vec![
            numbers(&[1.0, 2.0, 3.0]),
            numbers(&[4.0, 5.0, 6.0]),
        ]));
        let error = call_stats_builtin(
            "anova",
            vec![groups, record(&[("confidence", Value::Float(0.9))])],
        )
        .expect_err("anova does not read confidence");
        assert!(
            error.to_string().contains("'confidence'"),
            "unhelpful: {error}"
        );
    }

    #[test]
    fn wilcoxon_keeps_its_own_options() {
        let (a, b) = groups();
        for key in ["continuity", "method", "alternative"] {
            let value = if key == "continuity" {
                Value::Bool(true)
            } else if key == "method" {
                Value::Str("normal".into())
            } else {
                Value::Str("two_sided".into())
            };
            call_stats_builtin(
                "wilcoxon",
                vec![a.clone(), b.clone(), record(&[(key, value)])],
            )
            .unwrap_or_else(|error| panic!("wilcoxon should accept '{key}': {error}"));
        }
    }

    #[test]
    fn options_still_have_to_be_a_record() {
        let error = ttest(Some(Value::Str("welch".into())))
            .expect_err("a bare string is not an options record");
        assert!(error.to_string().contains("must be Record"), "{error}");
    }
}
