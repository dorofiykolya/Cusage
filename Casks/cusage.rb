cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.14.2"
  sha256 arm:   "5ad9ac682ea2787602bc089008cc51e6ed47c9b9b88e7401c43937a3c1ef4d51",
         intel: "a8e1da2a9f1aa6e053d9edd75437d1965bca894944f4ef4cc1c6e45eafce71cb"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
