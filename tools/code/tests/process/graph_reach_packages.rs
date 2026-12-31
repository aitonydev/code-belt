//! Reach of a file in the languages whose files name each other without a path: Java, Go, Python and
//! Ruby. Each case holds a test that the change reaches and one that it does not.

use serde_json::{Value, json};

use crate::graph::answer;
use crate::keys::workspace;

fn reached(files: &[(&str, &str)], changed: &str, arguments: &[&str]) -> Value {
    let root = workspace(files, false);
    let mut asked = vec!["reach", "--file", changed, "--json"];
    asked.extend(arguments);
    answer(root.path(), &asked, 0)
}

#[test]
fn a_java_change_reaches_the_tests_that_name_its_type_by_package_import_or_full_name() {
    let files = [
        ("pom.xml", "<project/>\n"),
        (
            "src/main/java/shop/Price.java",
            "package shop;\npublic class Price {}\n",
        ),
        (
            "src/main/java/shop/Cart.java",
            "package shop;\npublic class Cart { Price price; }\n",
        ),
        (
            "src/main/java/other/Price.java",
            "package other;\npublic class Price {}\n",
        ),
        (
            "src/test/java/shop/CartTests.java",
            "package shop;\nclass CartTests { Cart cart; }\n",
        ),
        (
            "src/test/java/web/WebTests.java",
            "package web;\nimport shop.*;\nclass WebTests { Price price; }\n",
        ),
        (
            "src/test/java/web/FullTests.java",
            "package web;\nclass FullTests { Object one = new shop.Price(); }\n",
        ),
        (
            "src/test/java/web/OtherTests.java",
            "package web;\nimport other.Price;\n// shop.Price\nclass OtherTests { Price price; String text = \"Cart\"; }\n",
        ),
        ("scripts/run.sh", "echo Price\n"),
    ];
    let found = reached(&files, "src/main/java/shop/Price.java", &[]);
    assert_eq!(
        found["value"]["tests"],
        json!([
            "src/test/java/shop/CartTests.java",
            "src/test/java/web/FullTests.java",
            "src/test/java/web/WebTests.java",
        ])
    );
    assert_eq!(
        found["value"]["leftOut"],
        json!([{"file": "scripts/run.sh", "reason": "other_language"}])
    );
}

#[test]
fn a_go_change_reaches_the_tests_of_its_package_and_of_the_packages_that_import_it() {
    let files = [
        ("go.mod", "module example.com/shop // the shop\n\ngo 1.24\n"),
        (
            "price/price.go",
            "package price\n\nfunc Of() int { return 1 }\n",
        ),
        ("price/round_test.go", "package price\n"),
        (
            "cart/cart.go",
            "package cart\n\nimport \"example.com/shop/price\"\n\nfunc Sum() int { return price.Of() }\n",
        ),
        (
            "cart/cart_test.go",
            "package cart_test\n\nimport \"example.com/shop/cart\"\n\nvar _ = cart.Sum\n",
        ),
        ("pricey/pricey.go", "package pricey\n"),
        ("pricey/pricey_test.go", "package pricey\n"),
    ];
    let found = reached(&files, "price/price.go", &[]);
    assert_eq!(
        found["value"]["tests"],
        json!(["cart/cart_test.go", "price/round_test.go"])
    );
}

#[test]
fn a_python_change_reaches_the_tests_that_import_it_by_package_relative_path_or_configuration() {
    let files = [
        ("pyproject.toml", "[project]\nname = \"shop\"\n"),
        ("src/shop/__init__.py", ""),
        ("src/shop/price.py", "def of(): return 1\n"),
        ("src/shop/cart.py", "from .price import of\n"),
        ("src/shop/types.py", ""),
        ("tests/conftest.py", "from shop import price\n"),
        ("tests/test_cart.py", "import shop.cart\n"),
        (
            "other/tests/test_types.py",
            "import types\nimport requests\n",
        ),
    ];
    let found = reached(&files, "src/shop/price.py", &[]);
    assert_eq!(
        found["value"]["tests"],
        json!(["tests/conftest.py", "tests/test_cart.py"])
    );
    let direct = reached(&files, "src/shop/price.py", &["--depth", "direct"]);
    assert_eq!(direct["value"]["tests"], json!(["tests/conftest.py"]));
}

#[test]
fn a_python_import_that_its_own_package_does_not_hold_is_a_gap() {
    let root = workspace(
        &[
            ("shop/__init__.py", ""),
            ("shop/price.py", ""),
            ("shop/cart.py", "from shop.tax import rate\n"),
        ],
        false,
    );
    let found = answer(
        root.path(),
        &["reach", "--file", "shop/price.py", "--json"],
        2,
    );
    let gaps = &found["coverage"]["gaps"];
    assert_eq!(gaps[0]["kind"], "unresolved_import", "{gaps}");
    assert_eq!(gaps[0]["specifier"], "shop.tax");
}

#[test]
fn a_ruby_change_reaches_the_tests_that_spell_its_constant() {
    let files = [
        ("app/models/price.rb", "class Price\nend\n"),
        (
            "app/models/cart.rb",
            "class Cart\n  def sum = Price.new\nend\n",
        ),
        (
            "test/models/cart_test.rb",
            "class CartTest\n  def test_sum = Cart.new.sum\nend\n",
        ),
        (
            "test/models/tax_test.rb",
            "# Price\nclass TaxTest\n  NAME = \"Price\"\nend\n",
        ),
    ];
    let found = reached(&files, "app/models/price.rb", &[]);
    assert_eq!(found["value"]["tests"], json!(["test/models/cart_test.rb"]));
}
